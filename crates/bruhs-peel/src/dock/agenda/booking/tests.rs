use super::*;
use peel::{Input, Session};

#[test]
fn agenda_booking_rechecks_notice_buffers_and_disabled_links_before_saving() {
    for mode in ["local", "provider", "expired", "disabled"] {
        let mut model = Sidebar::fixture();
        model.dock.page = Page::Calendar;
        let agenda = &mut model.dock.agenda;
        let link = SchedulingLink::new("Garden tour", 30);
        let now = 1_800_000_000_000;
        agenda.test_now = EpochMs::new(now).ok();
        Arc::make_mut(&mut agenda.preferences).add_link(link.clone(), now);
        let times = offered(&agenda.preferences, &link, &[], &[], now);
        let (start, end) = times[0];
        let conflict = Appointment {
            id: "new".into(),
            title: "New arrival".into(),
            color: None,
            notes: None,
            start_at: wall(end).unwrap().format(STORED).to_string(),
            end_at: wall(end + 60_000).unwrap().format(STORED).to_string(),
            start_at_ms: Some(end),
            end_at_ms: Some(end + 60_000),
            all_day: false,
        };
        match mode {
            "local" => Arc::make_mut(&mut agenda.events).push(conflict),
            "provider" => agenda.provider.push(conflict),
            "expired" => agenda.test_now = EpochMs::new(start).ok(),
            _ => Arc::make_mut(&mut agenda.preferences).links[0].enabled = false,
        }
        let expected = agenda.events.clone();
        agenda.links.visit = Some(Visit {
            link: Some(link),
            name: "Pat".into(),
            times: times.into(),
            changed: false,
            booked: None,
        });
        let mut ui = Session::new(model, 900., 650.);
        ui.take_requests();
        assert!(ui.input("booking-slot-0", Input::Activate), "{mode}");
        assert!(ui.node("booking-status").is_none(), "{mode}");
        assert!(Arc::ptr_eq(&ui.model().dock.agenda.events, &expected));
        assert!(ui.take_requests().is_empty());
        if mode == "disabled" {
            assert!(ui.node("booking-unavailable").is_some());
            assert!(ui.node("booking-slot-0").is_none());
        } else {
            assert!(ui.node("booking-changed").is_some(), "{mode}");
            let peel::Control::Field { value, .. } = &ui.node("booking-name").unwrap().control
            else {
                panic!()
            };
            assert_eq!(value, "Pat");
            assert!(ui.input("booking-slot-0", Input::Activate));
            assert!(ui.node("booking-status").is_some());
        }
    }
}
