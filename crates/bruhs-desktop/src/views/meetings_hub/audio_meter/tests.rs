use crate::server_client::ServerClient;
use crate::views::meetings_hub::{MeetingPrefs, MeetingsHub};
use bruhs_models::MeetingEvent;
use gpui::{AppContext as _, TestAppContext};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

#[gpui::test]
fn a_level_tick_updates_the_meter_without_notifying_the_hub(cx: &mut TestAppContext) {
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    let hub = cx.new(|cx| {
        MeetingsHub::new(
            ServerClient::new("http://127.0.0.1:9", "http://127.0.0.1:9").unwrap(),
            runtime,
            MeetingPrefs::default(),
            cx,
        )
    });
    hub.update(cx, |hub, _| hub.server_online = true);
    let hub_notifies = Rc::new(Cell::new(0));
    let count = hub_notifies.clone();
    let _observer = cx.update(|cx| cx.observe(&hub, move |_, _| count.set(count.get() + 1)));

    for level in [0.1, 0.4, 0.8] {
        hub.update(cx, |hub, cx| {
            hub.apply_meeting_event(
                MeetingEvent::AudioLevel {
                    meeting_id: "m-1".into(),
                    mic_rms: level,
                    sys_rms: Some(level / 2.0),
                },
                cx,
            );
        });
        cx.run_until_parked();
    }

    assert_eq!(hub_notifies.get(), 0);
    let meter = hub.read_with(cx, |hub, _| hub.audio_meter.clone());
    assert_eq!(
        meter.read_with(cx, |meter, _| meter.levels()),
        (0.8, Some(0.4))
    );
}
