use super::*;

#[test]
fn a_source_build_has_no_bundle() {
    // `cargo test` runs from target/, never inside an .app.
    assert!(bundle_dir().is_none());
    assert!(!bundled());
}

#[test]
fn outside_a_bundle_the_service_update_says_what_to_run() {
    assert_eq!(
        update_bundled_service(),
        Err("Run bruhs-server service install from this build.".to_string())
    );
}

#[test]
fn only_a_matching_health_body_identifies_a_helper() {
    let body = r#"{"ok":true,"app":"bruhs-server","version":"0.1.0","build":"abc"}"#;
    assert_eq!(identify(body, "bruhs-server").as_deref(), Some("abc"));
    assert_eq!(identify(body, "bruhs-capture"), None);
    assert_eq!(identify(r#"{"ok":true}"#, "bruhs-server"), None);
    assert_eq!(identify("<html>", "bruhs-server"), None);
}

/// A one-shot HTTP server on a free port that answers `reply`.
fn serve_once(reply: &'static str) -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        // `occupant` connects twice: the liveness check, then the probe.
        for stream in listener.incoming().take(2) {
            let mut stream = stream.unwrap();
            // Read the whole request, so closing does not reset it.
            let mut seen = Vec::new();
            let mut buf = [0_u8; 256];
            while !seen.ends_with(b"\r\n\r\n") {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => seen.extend_from_slice(&buf[..n]),
                }
            }
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    port
}

#[test]
fn the_port_occupant_is_probed() {
    let ours = serve_once(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"app\":\"bruhs-server\",\"build\":\"b1\"}",
        );
    assert_eq!(
        occupant(&HELPERS[0], ours),
        Occupant::Ours { build: "b1".into() }
    );
    let stranger = serve_once("HTTP/1.1 200 OK\r\n\r\nhello");
    assert_eq!(occupant(&HELPERS[0], stranger), Occupant::Stranger);
    let missing =
        serve_once("HTTP/1.1 404 Not Found\r\n\r\n{\"app\":\"bruhs-server\",\"build\":\"b1\"}");
    assert_eq!(occupant(&HELPERS[0], missing), Occupant::Stranger);
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    assert_eq!(occupant(&HELPERS[0], port), Occupant::Nobody);
}

#[test]
fn a_bound_port_answers() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    assert!(answering(port));
    drop(listener);
}
