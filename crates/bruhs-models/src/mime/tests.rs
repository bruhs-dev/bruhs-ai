use super::*;

fn mailbox<'a>(name: Option<&'a str>, address: &'a str) -> Mailbox<'a> {
    Mailbox { name, address }
}

fn message<'a>() -> Message<'a> {
    Message {
        from: mailbox(Some("Ann"), "ann@example.com"),
        message_id: "id@example.com",
        date: 0,
        subject: "Hi",
        text_body: "Hello\n",
        to: Vec::new(),
        cc: Vec::new(),
        bcc: Vec::new(),
        reply: None,
        attachments: Vec::new(),
    }
}

fn render(message: &Message<'_>, boundary: &str) -> String {
    let mut out = Vec::new();
    message.write_to(&mut out, boundary).unwrap();
    String::from_utf8(out).unwrap()
}

fn with_sink(write: impl FnOnce(&mut Sink<&mut Vec<u8>>)) -> String {
    let mut out = Vec::new();
    let mut sink = Sink::new(&mut out);
    write(&mut sink);
    sink.drain().unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn simple_message() {
    assert_eq!(
        render(&message(), "unused"),
        "From: \"Ann\" <ann@example.com>\r\n\
             Message-ID: <id@example.com>\r\n\
             Date: Thu, 1 Jan 1970 00:00:00 +0000\r\n\
             Subject: Hi\r\n\
             MIME-Version: 1.0\r\n\
             Content-Type: text/plain; charset=\"utf-8\"\r\n\
             Content-Transfer-Encoding: 7bit\r\n\r\n\
             Hello\r\n"
    );
}

#[test]
fn multipart_with_recipients_and_reply() {
    let references = vec!["a@x".to_string(), "b@x".to_string()];
    let message = Message {
        from: mailbox(None, "me@x"),
        subject: "",
        text_body: "",
        to: vec![mailbox(None, "to@x")],
        bcc: vec![mailbox(Some("B"), "b@x"), mailbox(None, "c@x")],
        reply: Some(("b@x", &references)),
        attachments: vec![Attachment {
            content_type: "application/octet-stream",
            file_name: "f.bin",
            bytes: b"Test",
        }],
        ..message()
    };
    assert_eq!(
        render(&message, "B1"),
        "From: <me@x>\r\n\
             Message-ID: <id@example.com>\r\n\
             Date: Thu, 1 Jan 1970 00:00:00 +0000\r\n\
             Subject: \r\n\
             To: <to@x>\r\n\
             Bcc: \"B\" <b@x>, <c@x>\r\n\
             In-Reply-To: <b@x>\r\n\
             References: <a@x> <b@x>\r\n\
             MIME-Version: 1.0\r\n\
             Content-Type: multipart/mixed; boundary=\"B1\"\r\n\r\n\
             \r\n--B1\r\n\
             Content-Type: text/plain; charset=\"utf-8\"\r\n\
             Content-Transfer-Encoding: 7bit\r\n\r\n\
             \r\n--B1\r\n\
             Content-Type: application/octet-stream\r\n\
             Content-Disposition: attachment; filename=\"f.bin\"\r\n\
             Content-Transfer-Encoding: base64\r\n\r\n\
             VGVzdA==\r\n\
             \r\n--B1--\r\n"
    );
}

#[test]
fn dates() {
    assert_eq!(rfc822_date(0), "Thu, 1 Jan 1970 00:00:00 +0000");
    assert_eq!(
        rfc822_date(253_402_300_799),
        "Fri, 31 Dec 9999 23:59:59 +0000"
    );
    assert_eq!(rfc822_date(951_782_400), "Tue, 29 Feb 2000 00:00:00 +0000");
    assert_eq!(
        rfc822_date(1_700_000_000),
        "Tue, 14 Nov 2023 22:13:20 +0000"
    );
    // Truncating division: one second before the epoch.
    assert_eq!(rfc822_date(-1), "Wed, 1 Jan 1970 00:00:-1 +0000");
}

#[test]
fn base64_lines_wrap_at_76() {
    assert_eq!(with_sink(|s| write_base64_lines(s, b"").unwrap()), "");
    assert_eq!(
        with_sink(|s| write_base64_lines(s, b"ro").unwrap()),
        "cm8=\r\n"
    );
    let text = with_sink(|s| write_base64_lines(s, &[b' '; 100]).unwrap());
    let lines: Vec<&str> = text.split("\r\n").collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].len(), 76);
    assert_eq!(lines[1], format!("{}IA==", "ICAg".repeat(14)));
    assert_eq!(lines[2], "");
    let exact = with_sink(|s| write_base64_lines(s, &[0; 57]).unwrap());
    assert_eq!(exact, format!("{}\r\n", "A".repeat(76)));
}

#[test]
fn encoding_choice() {
    assert_eq!(choose_encoding(b"plain\n", Context::Body), Encoding::Plain);
    assert_eq!(
        choose_encoding(b"trailing \nx", Context::Body),
        Encoding::Quoted { ascii: true }
    );
    assert_eq!(
        choose_encoding("é".as_bytes(), Context::Body),
        Encoding::Base64
    );
    // 77 bytes plus LF is one line of 78 counted bytes.
    let long = format!("{}\n", "a".repeat(77));
    assert_eq!(
        choose_encoding(long.as_bytes(), Context::Body),
        Encoding::Quoted { ascii: true }
    );
    let fits = format!("{}\n", "a".repeat(76));
    assert_eq!(
        choose_encoding(fits.as_bytes(), Context::Body),
        Encoding::Plain
    );
    // Headers ignore line breaks; attachments need CRLF.
    assert_eq!(choose_encoding(b"a\nb", Context::Header), Encoding::Plain);
    assert_eq!(
        choose_encoding(b"a\nbcdefgh", Context::Attachment),
        Encoding::Quoted { ascii: true }
    );
}

#[test]
fn quoted_printable_body_rules() {
    let body = |input: &[u8]| with_sink(|s| write_quoted_printable(s, input, true).unwrap());
    assert_eq!(body(b"a = b"), "a =3D b");
    assert_eq!(
        body(b"hello   \nworld   \r\n   "),
        "hello  =20\r\nworld  =20\r\n  =20"
    );
    // The previous byte is only tracked for literal bytes.
    assert_eq!(body(b"x\r\n\n"), "x\r\n\n");
    assert_eq!(
        body(&[b'a'; 100]),
        format!("{}=\r\n{}", "a".repeat(76), "a".repeat(24))
    );
    let attachment = |input: &[u8]| with_sink(|s| write_quoted_printable(s, input, false).unwrap());
    assert_eq!(attachment(b"a\r\nb "), "a=0D=0Ab=20");
}

#[test]
fn quoted_words() {
    let word = |value: &str| {
        let mut width = 0;
        let text = with_sink(|s| width = write_quoted_word(s, value).unwrap());
        (text, width)
    };
    assert_eq!(
        word("A \"B\" \\C"),
        ("\"A \\\"B\\\" \\\\C\"".to_string(), 13)
    );
    assert_eq!(word("a\r\nb"), ("\"ab\"".to_string(), 4));
    assert_eq!(word("é"), ("\"=?utf-8?B?w6k=?=\"".to_string(), 18));
    // A trailing space needs encoding; Q is shorter here than B.
    assert_eq!(
        word("abcdef "),
        ("\"=?us-ascii?Q?abcdef_?=\"".to_string(), 26)
    );
    assert_eq!(word("ab "), ("\"=?utf-8?B?YWIg?=\"".to_string(), 18));
}

#[test]
fn subject_encodings() {
    let subject = |value: &str| with_sink(|s| write_unstructured(s, value, 9).unwrap());
    assert_eq!(subject(""), "\r\n");
    assert_eq!(subject("a=b?"), "a=b?\r\n");
    let quoted = subject(&format!("{} é", "x".repeat(70)));
    assert_eq!(
        quoted,
        format!(
            "=?utf-8?Q?{}?=\r\n\t=?utf-8?Q?{}_=C3=A9?=\r\n",
            "x".repeat(53),
            "x".repeat(17)
        )
    );
    let encoded = subject(&"é".repeat(30));
    for line in encoded.split("\r\n").filter(|line| !line.is_empty()) {
        assert!(line.trim_start().starts_with("=?utf-8?B?"), "{line}");
        assert!(line.len() <= 76, "{line}");
    }
}

#[test]
fn mailbox_list_folds() {
    let long = "x".repeat(40);
    let list = [
        mailbox(Some("First Person"), "first@example.com"),
        mailbox(None, &long),
    ];
    let text = with_sink(|s| write_mailbox_list(s, &list, 4).unwrap());
    assert_eq!(
        text,
        format!("\"First Person\" <first@example.com>, \r\n\t<{long}>\r\n")
    );
}

#[test]
fn writer_errors_propagate() {
    struct Full;
    impl Write for Full {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("full"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    assert!(message().write_to(Full, "b").is_err());
}
