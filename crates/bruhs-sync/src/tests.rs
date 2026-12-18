use super::*;
#[test]
fn remote_sync_unicode_rewrites_and_truncated_frames() {
    let mut rx = View::default();
    let mut tx = View::default();
    for s in ["🙂", "🙃", "答案", "", "x\nq", "x\nq"] {
        let expected = format!("{}{}{}", "å".repeat(100), s, "終".repeat(20));
        let next = View::encode(&expected, 512).unwrap();
        if let Some(change) = tx.change(&next) {
            let frame = format!(
                ": pulse\r\n\r\nevent: {EVENT}\r\ndata: {}\r\n\r\n",
                serde_json::to_string(&change).unwrap()
            );
            let mut d = Decoder::default();
            let mut applied = 0;
            for part in frame.as_bytes().chunks(1) {
                d.feed(part, 512, |e| {
                    assert_eq!(
                        rx.apply::<String>(e, 512, |_| true)?.as_ref(),
                        Some(&expected)
                    );
                    applied += 1;
                    Ok(())
                })
                .unwrap();
            }
            assert_eq!(applied, 1);
        }
        assert_eq!(rx.cursor(), next.cursor());
        assert_eq!(
            rx.apply::<String>(next.initial(rx.cursor()), 512, |_| true),
            Ok(None)
        );
        tx = next;
    }
}

#[test]
fn remote_sync_scroll_keeps_escaped_unicode_rows_and_checks_offsets() {
    let rows = "你好\\n\"🏁".repeat(30);
    let mut client = View::encode(&format!("first\n{rows}"), 1024).unwrap();
    let expected = format!("{rows}\nnew");
    let next = View::encode(&expected, 1024).unwrap();
    let update = client.change(&next).unwrap();
    assert!(matches!(update, Update::Scroll { .. }));
    for skip in [usize::MAX, 0, 8] {
        let bad = Update::Scroll {
            base: client.id.clone(),
            skip,
            text: "\\nnew".into(),
            id: next.id.clone(),
        };
        assert!(client.apply::<String>(bad, 1024, |_| true).is_err());
    }
    assert_eq!(
        client.apply::<String>(update, 1024, |_| true),
        Ok(Some(expected))
    );
}

#[test]
fn remote_sync_rejects_malformed_stale_and_untrusted_bases() {
    let mut v = View::encode(&"a".repeat(200), 512).unwrap();
    let before = v.cursor().to_owned();
    let next = View::encode(&"a".repeat(210), 512).unwrap();
    assert_eq!(
        v.apply::<String>(v.change(&next).unwrap(), 512, |_| false),
        Err(Error::Invalid)
    );
    assert_eq!(v.cursor(), before);
    for keep in [usize::MAX, 150] {
        let x = Update::Splice {
            base: before.clone(),
            keep,
            tail: 100,
            text: String::new(),
            id: String::new(),
        };
        assert_eq!(v.apply::<String>(x, 512, |_| true), Err(Error::Gap));
    }
    assert_eq!(
        v.apply::<String>(next.initial(""), 12, |_| true),
        Err(Error::Oversize)
    );
    let mut decoder = Decoder::default();
    decoder
        .feed(
            b"event: bruhs-view-v1\ndata: {\"kind\":\"retry\"}\n",
            512,
            |_| panic!(),
        )
        .unwrap();
    assert_eq!(
        decoder.feed(&[b'x'; 2200], 512, |_| panic!()),
        Err(Error::Oversize)
    );
    assert_eq!(
        v.apply::<String>(Update::Revoked, 512, |_| true),
        Err(Error::Revoked)
    );
    assert_eq!(v.cursor(), "");
}
