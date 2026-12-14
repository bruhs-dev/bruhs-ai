//! Probe a Bruhs Connect host the way the phone does: `connect_probe <pairing link>`.
//! Sends one unauthenticated session read through the pinned transport and prints
//! the outcome and timing. Never uses the pairing secret.
use bruhs_mobile_client::{
    host::parse_pairing,
    transport::{HttpsTransport, PinnedHost, Transport, WireRequest, REQUEST_TIMEOUT},
};
use reqwest::Method;

#[tokio::main]
async fn main() {
    let link = std::env::args()
        .nth(1)
        .expect("usage: connect_probe <pairing link>");
    let pairing = parse_pairing(&link, false).expect("pairing link");
    let started = std::time::Instant::now();
    let result = HttpsTransport::new()
        .expect("transport")
        .send(WireRequest {
            url: format!("{}/api/mobile/session", pairing.origin)
                .parse()
                .expect("session URL"),
            method: Method::GET,
            token: Some("probe".into()),
            body: None,
            content_type: None,
            max_bytes: 64 * 1024,
            deadline: REQUEST_TIMEOUT,
            pin: pairing.pin.map(|pin| PinnedHost {
                pin,
                addresses: pairing.addresses.clone(),
                peer: pairing.peer.clone(),
            }),
        })
        .await;
    match result {
        Ok(response) => println!(
            "status {} in {:?}: {}",
            response.status,
            started.elapsed(),
            String::from_utf8_lossy(&response.body)
        ),
        Err(error) => println!("failed in {:?}: {}", started.elapsed(), error.message),
    }
}
