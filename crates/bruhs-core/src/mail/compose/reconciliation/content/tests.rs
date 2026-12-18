use super::*;

const ID: &str = "bruhs.immutable@example.test";
const MIME: &[u8] = b"From: sender@example.test\r\nTo: first@example.test, second@example.test\r\nBcc: private@example.test\r\nSubject: Reviewed\r\nMessage-ID: <bruhs.immutable@example.test>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\nExact reviewed body\r\n";

#[test]
fn sent_copy_accepts_only_transport_additions_and_lossless_header_folding() {
    let mut candidate =
        b"Received: from provider.example.test\r\nX-Received: by provider\r\n".to_vec();
    candidate.extend_from_slice(MIME);
    assert!(matches_bytes(MIME, ID, &candidate));
    let folded = String::from_utf8(MIME.to_vec()).unwrap().replace(
        "first@example.test, second",
        "first@example.test,\r\n second",
    );
    assert!(matches_bytes(MIME, ID, folded.as_bytes()));
}

#[test]
fn sent_copy_rejects_changed_identity_headers_body_and_unreviewed_headers() {
    let original = std::str::from_utf8(MIME).unwrap();
    for (before, after) in [
        ("sender@example.test", "foreign@example.test"),
        ("first@example.test", "different@example.test"),
        ("Bcc: private@example.test\r\n", ""),
        ("Reviewed", "Different"),
        ("Subject: Reviewed\r\n", "Subject: Reviewed \r\n"),
        ("bruhs.immutable", "bruhs.other"),
        ("Exact reviewed body", "Different body"),
        (
            "MIME-Version: 1.0",
            "Sender: foreign@example.test\r\nMIME-Version: 1.0",
        ),
        (
            "Message-ID:",
            "Message-ID: <duplicate@example.test>\r\nMessage-ID:",
        ),
    ] {
        assert!(
            !matches_bytes(MIME, ID, original.replace(before, after).as_bytes()),
            "{before}"
        );
    }
    assert!(!matches_bytes(MIME, "different@example.test", MIME));
}

#[test]
fn sent_copy_never_uses_lossy_text_or_equivalent_reencoding_as_a_positive_proof() {
    let mut changed = MIME.to_vec();
    changed.push(0xff);
    assert!(!matches_bytes(MIME, ID, &changed));
    let original = b"From: sender@example.test\r\nMessage-ID: <bruhs.immutable@example.test>\r\nContent-Transfer-Encoding: 8bit\r\n\r\nhello";
    let reencoded = b"From: sender@example.test\r\nMessage-ID: <bruhs.immutable@example.test>\r\nContent-Transfer-Encoding: base64\r\n\r\naGVsbG8=";
    assert!(!matches_bytes(original, ID, reencoded));
}

#[test]
fn sent_copy_rejects_invalid_headers_and_an_unbounded_header_prefix() {
    let malformed = std::str::from_utf8(MIME).unwrap().replace(
        "Subject: Reviewed",
        "Subject: Reviewed\nSender: bad@example.test",
    );
    assert!(!matches_bytes(MIME, ID, malformed.as_bytes()));
    let mut huge = vec![b'a'; MAX_HEADERS_BYTES];
    huge.extend_from_slice(MIME);
    assert!(!matches_bytes(MIME, ID, &huge));
}
