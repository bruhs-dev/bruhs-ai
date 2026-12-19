use super::{PermissionMode, PersistedEnum, Priority, Role, WorkItemStatus};
use bruhs_models::{AppView, CalendarMode, TaskViewMode};

fn round_trips<T: PersistedEnum + PartialEq + std::fmt::Debug>(values: &[T]) {
    for value in values {
        assert_eq!(&T::from_persisted(value.persisted_str()), value);
    }
}

#[test]
fn every_variant_reads_back_as_itself() {
    round_trips(PermissionMode::all());
    round_trips(&[TaskViewMode::Board, TaskViewMode::List]);
    round_trips(&[CalendarMode::Day, CalendarMode::Week, CalendarMode::Month]);
    round_trips(&[
        AppView::Inbox,
        AppView::Knowledge,
        AppView::Chat,
        AppView::Tasks,
        AppView::Calendar,
        AppView::Life,
        AppView::Automations,
        AppView::Meetings,
        AppView::People,
        AppView::Usage,
        AppView::Settings,
        AppView::Search,
        AppView::Terminal,
    ]);
    round_trips(&[
        WorkItemStatus::Backlog,
        WorkItemStatus::Todo,
        WorkItemStatus::InProgress,
        WorkItemStatus::Done,
        WorkItemStatus::Canceled,
    ]);
    round_trips(&[
        Priority::None,
        Priority::Urgent,
        Priority::High,
        Priority::Medium,
        Priority::Low,
    ]);
    round_trips(&[Role::User, Role::Assistant, Role::Tool]);
}

#[test]
fn unknown_strings_fall_back_like_earlier_builds() {
    assert_eq!(
        PermissionMode::from_persisted("yolo"),
        PermissionMode::Default
    );
    assert_eq!(TaskViewMode::from_persisted(""), TaskViewMode::List);
    assert_eq!(CalendarMode::from_persisted("year"), CalendarMode::Month);
    assert_eq!(AppView::from_persisted("meeting_detail"), AppView::Chat);
    assert_eq!(
        WorkItemStatus::from_persisted("blocked"),
        WorkItemStatus::Backlog
    );
    assert_eq!(Priority::from_persisted("p0"), Priority::None);
    assert_eq!(Role::from_persisted("system"), Role::Assistant);
}
