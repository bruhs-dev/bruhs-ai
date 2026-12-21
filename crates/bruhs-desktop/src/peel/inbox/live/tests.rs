use super::*;
use bruhs_mock_http::{
    matchers::{method, path},
    Mock, MockServer, ResponseTemplate,
};
use bruhs_models::mail::MailboxRevision;

#[tokio::test]
async fn connected_inbox_stream_decodes_ordered_events_and_aborts_on_leave() {
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let events = [
        MailStreamEvent::StreamOpened,
        MailStreamEvent::MailboxChanged(MailboxRevision {
            mailbox_id: "box-a".into(),
            revision: 9,
        }),
    ];
    let text = format!(
        "data: {}\n\ndata: not json\n\ndata: {}\n\n",
        serde_json::to_string(&events[0]).unwrap(),
        serde_json::to_string(&events[1]).unwrap()
    );
    Mock::given(method("GET"))
        .and(path(MAIL_EVENTS_STREAM))
        .respond_with(ResponseTemplate::new(200).set_body_string(text))
        .mount(&server)
        .await;
    let configured = Arc::new(OnceLock::from(Some(Arc::new(client))));
    let mut stream = Stream::start(&Handle::current(), configured);
    let mut received = Vec::new();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while received.len() < 4 {
            received.extend(stream.next().await.expect("live event batch"));
        }
    })
    .await
    .expect("synthetic stream timed out");
    assert_eq!(
        received[..4],
        [
            Update::Event(events[0].clone()),
            Update::Unreadable,
            Update::Event(events[1].clone()),
            Update::Disconnected,
        ]
    );
    let handle = stream._cancel.0.clone();
    drop(stream);
    tokio::task::yield_now().await;
    assert!(handle.is_finished());
    let requests = server.received_requests().await.unwrap();
    assert!(!requests.is_empty());
    assert!(requests
        .iter()
        .all(|request| request.url.path() == MAIL_EVENTS_STREAM));
}
