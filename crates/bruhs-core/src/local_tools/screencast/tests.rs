use std::{sync::Arc, time::Duration};

use bruhs_models::{
    crew::{MIN_FRAME_MS, VIEWERS_FULL},
    local_tools::{ComputerState, Viewport, COMPUTER_VIEWPORT},
};
use serde_json::{json, Value};
use tokio::sync::watch;

use super::{fake_chrome::FakeChrome, run_screencast, ScreencastHub};
use crate::local_tools::{ProcessPolicy, ToolError};

const WAIT: Duration = Duration::from_millis(20);

fn frame(session: u64, data: &[u8]) -> Value {
    sized_frame(session, data, 1280.0, 800.0)
}

fn sized_frame(session: u64, data: &[u8], width: f64, height: f64) -> Value {
    json!({
        "method": "Page.screencastFrame",
        "params": {
            "data": bruhs_models::base64::STANDARD.encode(data),
            "metadata": {"deviceWidth": width, "deviceHeight": height, "offsetTop": 0, "pageScaleFactor": 1, "scrollOffsetX": 0, "scrollOffsetY": 0},
            "sessionId": session,
        },
    })
}

#[tokio::test]
async fn a_viewer_waits_for_its_ack_and_then_gets_the_newest_frame_not_a_backlog() {
    let hub = ScreencastHub::new(1 << 20);
    let mut viewer = hub.viewer().unwrap();
    hub.publish(vec![1]);
    assert_eq!(&*viewer.next_frame().await.unwrap(), &[1]);
    hub.publish(vec![2]);
    hub.publish(vec![3]);
    assert!(
        tokio::time::timeout(WAIT, viewer.next_frame())
            .await
            .is_err(),
        "a frame is still unacked"
    );
    viewer.ack();
    assert_eq!(&*viewer.next_frame().await.unwrap(), &[3]);
    viewer.ack();
    assert!(
        tokio::time::timeout(WAIT, viewer.next_frame())
            .await
            .is_err(),
        "nothing new"
    );
}

#[tokio::test]
async fn viewers_are_independent_and_a_fifth_is_refused() {
    let hub = ScreencastHub::new(4);
    let mut fast = hub.viewer().unwrap();
    let mut slow = hub.viewer().unwrap();
    hub.publish(vec![1]);
    assert_eq!(&*slow.next_frame().await.unwrap(), &[1]);
    // The slow viewer never acks; the fast one keeps getting frames.
    for n in 1..=3u8 {
        if n > 1 {
            hub.publish(vec![n]);
        }
        assert_eq!(&*fast.next_frame().await.unwrap(), &[n]);
        fast.ack();
    }
    assert!(tokio::time::timeout(WAIT, slow.next_frame()).await.is_err());
    let third = hub.viewer().unwrap();
    let _fourth = hub.viewer().unwrap();
    assert_eq!(*hub.watching().borrow(), 4);
    assert!(hub.watched());
    let error = hub.viewer().unwrap_err();
    assert!(
        matches!(&error, ToolError::Refused(message) if message == VIEWERS_FULL),
        "{error:?}"
    );
    drop(third);
    assert_eq!(*hub.watching().borrow(), 3);
    let _again = hub.viewer().unwrap();
    // A frame over the budget is never delivered.
    hub.publish(vec![0; 5]);
    assert!(tokio::time::timeout(WAIT, fast.next_frame()).await.is_err());
    hub.publish(vec![9]);
    assert_eq!(&*fast.next_frame().await.unwrap(), &[9]);
}

#[tokio::test]
async fn a_new_viewer_sees_the_current_frame_and_every_viewer_hears_the_end() {
    let hub = ScreencastHub::new(1 << 20);
    hub.publish(vec![7]);
    let mut late = hub.viewer().unwrap();
    assert_eq!(&*late.next_frame().await.unwrap(), &[7]);
    let mut fresh = hub.viewer().unwrap();
    hub.end();
    // Ended, even with a frame unacked.
    assert!(late.next_frame().await.is_none());
    assert!(fresh.next_frame().await.is_none());
    assert!(hub.viewer().is_err());
    drop((late, fresh));
    assert!(!hub.watched());
}

#[tokio::test]
async fn chrome_frames_are_acked_no_faster_than_ten_a_second_and_only_while_watched() {
    let mut chrome = FakeChrome::start().await;
    let hub = ScreencastHub::new(1 << 20);
    let (state, _) = watch::channel(ComputerState::default());
    let task = tokio::spawn(run_screencast(
        chrome.url.clone(),
        Arc::clone(&hub),
        state,
        ProcessPolicy::default(),
    ));
    chrome
        .wait_for("Page.enable", |chrome| chrome.count("Page.enable") == 1)
        .await;
    chrome.settle(Duration::from_millis(50)).await;
    assert_eq!(chrome.count("Page.startScreencast"), 0, "nobody watches");
    // This viewer never acks while Chrome sends frames.
    let mut viewer = hub.viewer().unwrap();
    chrome
        .wait_for("the screencast to start", |chrome| {
            chrome.count("Page.startScreencast") == 1
        })
        .await;
    assert_eq!(
        chrome.calls("Page.startScreencast")[0].params,
        json!({"format": "jpeg", "quality": 70, "maxWidth": 1280, "maxHeight": 800})
    );
    chrome.send(frame(1, b"one"));
    tokio::time::sleep(Duration::from_millis(10)).await;
    chrome.send(frame(2, b"two"));
    chrome
        .wait_for("two acks", |chrome| {
            chrome.count("Page.screencastFrameAck") == 2
        })
        .await;
    let acks = chrome.calls("Page.screencastFrameAck");
    assert_eq!(acks[0].params, json!({"sessionId": 1}));
    assert_eq!(acks[1].params, json!({"sessionId": 2}));
    let gap = acks[1].at.duration_since(acks[0].at);
    // Less a loopback hop, which can delay the first ack's arrival.
    assert!(
        gap >= Duration::from_millis(MIN_FRAME_MS - 2),
        "acked {gap:?} apart"
    );
    assert_eq!(&*viewer.next_frame().await.unwrap(), b"two");
    drop(viewer);
    chrome
        .wait_for("the screencast to stop", |chrome| {
            chrome.count("Page.stopScreencast") == 1
        })
        .await;
    task.abort();
}

#[tokio::test]
async fn the_url_follows_main_frame_navigations() {
    let mut chrome = FakeChrome::start().await;
    let hub = ScreencastHub::new(1 << 20);
    let (state, mut states) = watch::channel(ComputerState::default());
    let task = tokio::spawn(run_screencast(
        chrome.url.clone(),
        hub,
        state,
        ProcessPolicy::default(),
    ));
    chrome
        .wait_for("Page.enable", |chrome| chrome.count("Page.enable") == 1)
        .await;
    chrome.send(json!({"method": "Page.frameNavigated", "params": {"frame": {"id": "child", "parentId": "main", "url": "https://ads.test/"}}}));
    chrome.send(json!({"method": "Page.frameNavigated", "params": {"frame": {"id": "main", "url": "https://a.test/"}}}));
    let seen = tokio::time::timeout(
        Duration::from_secs(5),
        states.wait_for(|state| state.url.is_some()),
    )
    .await
    .unwrap()
    .unwrap()
    .url
    .clone();
    assert_eq!(seen.as_deref(), Some("https://a.test/"));
    chrome.send(json!({"method": "Page.navigatedWithinDocument", "params": {"frameId": "child", "url": "https://ads.test/#x"}}));
    chrome.send(json!({"method": "Page.navigatedWithinDocument", "params": {"frameId": "main", "url": "https://a.test/#inbox"}}));
    let seen = tokio::time::timeout(
        Duration::from_secs(5),
        states.wait_for(|state| state.url.as_deref() != Some("https://a.test/")),
    )
    .await
    .unwrap()
    .unwrap()
    .url
    .clone();
    assert_eq!(seen.as_deref(), Some("https://a.test/#inbox"));
    task.abort();
}

#[tokio::test]
async fn a_window_is_sized_from_its_frames() {
    for headed in [true, false] {
        let mut chrome = FakeChrome::start().await;
        let hub = ScreencastHub::new(1 << 20);
        let (state, states) = watch::channel(ComputerState {
            headed,
            ..ComputerState::default()
        });
        let task = tokio::spawn(run_screencast(
            chrome.url.clone(),
            Arc::clone(&hub),
            state,
            ProcessPolicy::default(),
        ));
        let mut viewer = hub.viewer().unwrap();
        chrome
            .wait_for("the screencast to start", |chrome| {
                chrome.count("Page.startScreencast") == 1
            })
            .await;
        chrome.send(sized_frame(1, b"x", 1000.0, 640.0));
        assert_eq!(&*viewer.next_frame().await.unwrap(), b"x");
        chrome
            .wait_for("the ack", |chrome| {
                chrome.count("Page.screencastFrameAck") == 1
            })
            .await;
        let viewport = states.borrow().viewport;
        if headed {
            assert_eq!(
                viewport,
                Viewport {
                    width: 1000,
                    height: 640
                }
            );
        } else {
            assert_eq!(viewport, COMPUTER_VIEWPORT, "headless stays 1280 by 800");
        }
        task.abort();
    }
}

#[tokio::test]
async fn the_screencast_ends_with_its_page() {
    let mut chrome = FakeChrome::start().await;
    let hub = ScreencastHub::new(1 << 20);
    let (state, _) = watch::channel(ComputerState::default());
    let task = tokio::spawn(run_screencast(
        chrome.url.clone(),
        Arc::clone(&hub),
        state,
        ProcessPolicy::default(),
    ));
    let _viewer = hub.viewer().unwrap();
    chrome
        .wait_for("the screencast to start", |chrome| {
            chrome.count("Page.startScreencast") == 1
        })
        .await;
    chrome.hang_up();
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("the screencast ends when its page goes")
        .unwrap();
}
