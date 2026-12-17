//! PM-53: each layout switches at the web's own breakpoint. Web docks the
//! sidebar and the task detail from `sm` (640px), the right panel and the
//! Tasks project list from `md` (768px), the document's metadata column
//! from `lg` (1024px), and puts booking times in two columns from `sm`.

use super::{
    docked_right_panel_range, docked_right_panel_width, AppView, DesktopCalendarMode, Workspace,
    RIGHT_PANEL_MIN_WIDTH_PX, WORKSPACE_RIGHT_PANEL_WIDTH_PX,
};
use crate::{app_state::DesktopState, theme};
use bruhs_models::KnowledgeDocument;
use bruhs_ui::zoom::px;
use gpui::{size, AppContext, Bounds, Entity, Pixels, TestAppContext, VisualTestContext};
use std::{cell::RefCell, rc::Rc};

fn workspace(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().expect("desktop state"));
    });
    let captured = Rc::new(RefCell::new(None));
    let capture = captured.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *capture.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = captured.borrow().clone().expect("workspace");
    cx.run_until_parked();
    (workspace, cx)
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

fn shown(cx: &mut VisualTestContext, selector: &'static str) -> bool {
    cx.debug_bounds(selector).is_some()
}

fn open_tasks_panel(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update(cx, |workspace, cx| {
        workspace.active_view = AppView::Chat;
        workspace.sidebar_visible = true;
        workspace.tasks_panel_visible = true;
        cx.notify();
    });
    cx.run_until_parked();
}

/// The shared `clamp_panel_width`, with web's own cases: at least 360px, at
/// most 70% of the window, never so wide the chat column collapses.
#[test]
fn the_right_panel_width_matches_web() {
    use bruhs_models::logic::layout;
    assert_eq!(
        f64::from(WORKSPACE_RIGHT_PANEL_WIDTH_PX),
        layout::RIGHT_PANEL_DEFAULT_WIDTH
    );
    assert_eq!(
        f64::from(RIGHT_PANEL_MIN_WIDTH_PX),
        layout::RIGHT_PANEL_MIN_WIDTH
    );
    assert_eq!(docked_right_panel_width(540.0, 1440.0, 0.0), 540.0);
    assert_eq!(docked_right_panel_width(100.0, 1440.0, 0.0), 360.0);
    assert_eq!(docked_right_panel_width(2000.0, 1440.0, 0.0), 1008.0);
    assert_eq!(docked_right_panel_width(600.0, 800.0, 0.0), 440.0);
    // Beside the docked sidebar the chat keeps its 360px.
    assert_eq!(docked_right_panel_width(540.0, 800.0, 248.0), 192.0);
    assert_eq!(docked_right_panel_range(800.0, 248.0), (192.0, 192.0));
}

/// At the window's 640px minimum the sidebar docks, as web's does from
/// `sm`; the right panel stays a 384px drawer over a scrim that closes it
/// until `md`, where it docks and leaves the chat its 360px.
#[gpui::test]
fn the_sidebar_docks_from_sm_and_the_right_panel_from_md_like_web(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    cx.simulate_resize(size(px(640.0), px(480.0)));
    open_tasks_panel(&workspace, cx);
    assert!(shown(cx, "desktop-workspace-sidebar"), "docked from sm");
    assert!(!shown(cx, "desktop-compact-sidebar-drawer"));
    let sidebar = bounds(cx, "desktop-workspace-sidebar");
    assert_eq!(sidebar.left(), px(0.0));

    let drawer = bounds(cx, "desktop-compact-tasks-panel");
    assert_eq!(drawer.size.width, px(384.0), "web w-[min(88vw,24rem)]");
    assert_eq!(drawer.right(), px(640.0));
    assert!(shown(cx, "desktop-compact-right-panel-backdrop"));
    // The scrim covers the docked sidebar too; a click on it closes the
    // panel, as web's `md:hidden` scrim does.
    cx.simulate_click(gpui::point(px(40.0), px(240.0)), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(!shown(cx, "desktop-compact-tasks-panel"));
    assert!(!shown(cx, "desktop-compact-right-panel-backdrop"));
    workspace.read_with(cx, |workspace, _| {
        assert!(!workspace.right_panel_open(), "the scrim closed the panel");
        assert!(workspace.sidebar_visible, "and left the sidebar docked");
    });

    // From md the panel docks. Beside the docked sidebar the chat keeps
    // web's 360px minimum and the panel gives way.
    cx.simulate_resize(size(px(800.0), px(600.0)));
    open_tasks_panel(&workspace, cx);
    assert!(!shown(cx, "desktop-compact-tasks-panel"));
    assert!(!shown(cx, "desktop-compact-right-panel-backdrop"));
    let sidebar = bounds(cx, "desktop-workspace-sidebar");
    let panel = bounds(cx, "desktop-right-panel");
    assert_eq!(panel.right(), px(800.0));
    let chat = f32::from(panel.left() - sidebar.right());
    assert!(
        (359.0..=361.0).contains(&chat),
        "the chat keeps 360px beside the panel: {chat}"
    );

    // The window's room, not a rescaled split, sets the width: hiding the
    // sidebar gives the panel its remembered 540px back as far as web's
    // clamp allows (440px at 800px), and a wide window all of it.
    workspace.update(cx, |workspace, cx| {
        workspace.sidebar_visible = false;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(bounds(cx, "desktop-right-panel").size.width, px(440.0));
    cx.simulate_resize(size(px(1440.0), px(900.0)));
    cx.run_until_parked();
    assert_eq!(bounds(cx, "desktop-right-panel").size.width, px(540.0));
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.right_panel_width, 540.0, "never rewritten");
    });
}

#[gpui::test]
fn peel_matches_right_panel_and_sidebar_across_resizes(cx: &mut TestAppContext) {
    use bruhs_peel::{
        chat::{desktop_with_files, DesktopServices, FileStore},
        panel::{Backend, Page, Read, Snapshot},
    };
    use peel::{Input, Session};
    struct Empty;
    impl Backend for Empty {
        fn read(&self, _: &str, _: Read) -> Result<Page, String> {
            panic!("unexpected read")
        }
        fn tasks(
            &self,
            after: Option<u64>,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Snapshot>>> {
            Box::pin(async move {
                if after.is_some() {
                    std::future::pending::<()>().await;
                }
                Snapshot {
                    version: 1,
                    tasks: Vec::new(),
                }
            })
        }
        fn stop(&self, _: &str) -> Result<(), String> {
            panic!("unexpected stop")
        }
        fn dismiss(&self, _: &str) -> Result<(), String> {
            panic!("unexpected dismissal")
        }
    }
    let root = bruhs_os::temp::tempdir().expect("test project");
    let model = desktop_with_files(
        None,
        Some(root.path()),
        "codex/fixture".into(),
        |_| panic!("catalog"),
        None,
        DesktopServices::from(FileStore::new(|_, _| panic!("upload"), |_| false)).with_panel(Empty),
        |_| panic!("send"),
    )
    .expect("Peel desktop");
    let mut ui = Session::new(model, 1280., 740.);
    let (workspace, cx) = workspace(cx);
    workspace.update_in(cx, |w, window, cx| {
        w.active_view = AppView::Chat;
        w.sidebar_visible = true;
        w.toggle_panel(&super::TogglePanel, window, cx);
        assert!(w.panel_launcher_visible);
        w.toggle_tasks(&super::ToggleTasks, window, cx);
    });
    assert!(ui.input("panel-toggle", Input::Activate));
    let focus = ui.take_focus();
    assert!(ui.character('t', focus));
    ui.poll_local(|| {});
    assert!(ui.node("panel-no-tasks").is_some());
    for width in [1280u16, 800, 768, 767, 680, 640, 639, 1440] {
        cx.simulate_resize(size(px(f32::from(width)), px(740.)));
        cx.run_until_parked();
        ui.resize(f64::from(width), 740.);
        let overlay = shown(cx, "desktop-compact-right-panel-backdrop");
        let panel = bounds(
            cx,
            if overlay {
                "desktop-compact-tasks-panel"
            } else {
                "desktop-right-panel"
            },
        );
        assert_eq!(ui.dialog_bounds().is_some(), overlay, "overlay at {width}");
        let rect = ui.dialog_bounds().unwrap_or_else(|| {
            ui.backgrounds()
                .iter()
                .map(|bg| bg.bounds)
                .find(|r| r.x > 0. && r.height == 740. && r.x + r.width == f64::from(width))
                .expect("docked panel background")
        });
        let gpui = (
            f64::from(f32::from(panel.left())),
            f64::from(f32::from(panel.size.width)),
        );
        eprintln!(
            "panel {width} GPUI {gpui:?} Peel {:?} overlay {overlay}",
            (rect.x, rect.width)
        );
        assert_eq!((rect.x, rect.width), gpui, "right panel at {width}");
        assert!(ui.node("panel-no-tasks").is_some());
        workspace.update_in(cx, |w, window, cx| {
            w.close_panel(&super::ClosePanel, window, cx)
        });
        cx.run_until_parked();
        assert!(ui.input("panel-close", Input::Activate));
        assert_eq!(
            ui.node("filter").is_some() && ui.node("draft").is_some(),
            shown(cx, "desktop-workspace-sidebar"),
            "sidebar at {width}"
        );
        workspace.update_in(cx, |w, window, cx| {
            w.toggle_panel(&super::TogglePanel, window, cx);
            assert!(w.tasks_panel_visible);
        });
        assert!(ui.input("panel-toggle", Input::Activate));
        ui.poll_local(|| {});
        assert!(
            ui.node("panel-no-tasks").is_some(),
            "reopen tasks at {width}"
        );
    }
    cx.run_until_parked();
    let start = gpui::point(px(902.), px(306.));
    let end = gpui::point(px(782.), px(306.));
    let left = gpui::MouseButton::Left;
    cx.simulate_mouse_move(start, None, gpui::Modifiers::default());
    cx.simulate_mouse_down(start, left, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.simulate_mouse_move(end, Some(left), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.simulate_mouse_up(end, left, gpui::Modifiers::default());
    cx.run_until_parked();
    let expected = bounds(cx, "desktop-right-panel");
    assert_eq!(expected.size.width, px(660.));
    let handle = ui
        .node("panel-resize")
        .expect("docked panel has a resize handle");
    assert_eq!((handle.bounds.x, handle.bounds.width), (896., 9.));
    use peel::DividerEvent::*;
    for event in [Press(902), Move(782), Release] {
        assert!(ui.input("panel-resize", Input::Divider(event)));
    }
    for width in [1440., 800., 639., 1280., 1440.] {
        cx.simulate_resize(size(px(width), px(740.)));
        cx.run_until_parked();
        ui.resize(f64::from(width), 740.);
        if width < 768. {
            assert!(ui.node("panel-resize").is_none());
            assert!(shown(cx, "desktop-compact-right-panel-backdrop"));
        } else {
            let handle = ui.node("panel-resize").unwrap().bounds;
            let gp = bounds(cx, "desktop-right-panel");
            assert_eq!(
                handle.x + 4.,
                f64::from(f32::from(gp.left())),
                "after drag at {width}"
            );
        }
        assert!(ui.node("panel-no-tasks").is_some());
    }
}

/// The Tasks page: the projects sit in the app's sidebar while it docks,
/// from `sm` ("Projects" opens them below), and the task detail docks from
/// `sm` too (a drawer below).
#[gpui::test]
fn tasks_dock_projects_with_the_sidebar_and_the_detail_from_sm(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.active_view = AppView::Tasks;
        workspace.sidebar_visible = true;
        workspace.task_create_title_input.update(cx, |input, cx| {
            input.set_value("Narrow detail", window, cx);
        });
        workspace.create_task_from_title_input(window, cx);
        workspace.selected_work_item_id = workspace.work_items.last().map(|item| item.id.clone());
        cx.notify();
    });
    for (width, projects_docked, detail_drawer) in [
        (600.0, false, true),
        (700.0, true, false),
        (800.0, true, false),
    ] {
        cx.simulate_resize(size(px(width), px(700.0)));
        cx.run_until_parked();
        assert_eq!(
            shown(cx, "desktop-project-sidebar"),
            projects_docked,
            "project list at {width}px"
        );
        assert_eq!(
            shown(cx, "desktop-task-open-projects"),
            !projects_docked,
            "Projects button at {width}px"
        );
        assert!(shown(cx, "desktop-task-detail"), "detail at {width}px");
        assert_eq!(
            shown(cx, "desktop-compact-task-detail"),
            detail_drawer,
            "detail drawer at {width}px"
        );
    }
}

/// Web `lg:grid-cols-[minmax(0,1fr)_18rem]`: a document's metadata column
/// sits under the editor below 1024px and beside it from there.
#[gpui::test]
fn the_document_metadata_column_docks_from_lg_like_web(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        let mut plan = KnowledgeDocument::new("Plan", "Body", 1);
        plan.id = "plan".into();
        workspace.knowledge_documents = vec![plan];
        workspace.select_knowledge_document("plan", window, cx);
    });
    cx.simulate_resize(size(px(1000.0), px(1400.0)));
    cx.run_until_parked();
    let body = bounds(cx, "desktop-knowledge-body");
    let meta = bounds(cx, "desktop-knowledge-document-meta");
    assert!(meta.top() >= body.bottom(), "under the editor below lg");

    cx.simulate_resize(size(px(1100.0), px(1400.0)));
    cx.run_until_parked();
    let body = bounds(cx, "desktop-knowledge-body");
    let meta = bounds(cx, "desktop-knowledge-document-meta");
    assert!(meta.left() >= body.right(), "beside the editor from lg");
    assert_eq!(meta.size.width, px(288.0), "web 18rem");
}

/// Web `sm:grid-cols-2`: booking times in two columns from 640px.
#[gpui::test]
fn booking_times_use_two_columns_from_sm_like_web(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        let link = bruhs_models::SchedulingLink::new("Intro call", 30);
        let slug = link.slug.clone();
        workspace.scheduling_preferences.availability[0].weekdays = (0..=6).collect();
        workspace.scheduling_preferences.links = vec![link];
        workspace.open_booking_page(slug, window, cx);
    });
    cx.simulate_resize(size(px(600.0), px(900.0)));
    cx.run_until_parked();
    let first = bounds(cx, "desktop-booking-slot-0");
    let second = bounds(cx, "desktop-booking-slot-1");
    assert!(second.top() >= first.bottom(), "one column below sm");

    cx.simulate_resize(size(px(640.0), px(900.0)));
    cx.run_until_parked();
    let first = bounds(cx, "desktop-booking-slot-0");
    let second = bounds(cx, "desktop-booking-slot-1");
    assert_eq!(second.top(), first.top(), "two columns from sm");
    assert!(second.left() >= first.right());
}

/// With the sidebar docked at 640px a page is about 390px wide. A page's
/// header stays on the top bar's one row: its subtitle and secondary
/// actions give way, never the title, and nothing runs past the window.
/// (gpui misplaces a wrapping row's trailing group, so headers no longer
/// wrap as the web's did.)
#[gpui::test]
fn narrow_page_headers_stay_in_the_top_bar(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    cx.simulate_resize(size(px(640.0), px(480.0)));
    let inside = |cx: &mut VisualTestContext, selector: &'static str| {
        let element = bounds(cx, selector);
        assert!(
            element.right() <= px(640.0),
            "{selector} runs past the window: {element:?}"
        );
        element
    };
    let show = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext, view: AppView| {
        workspace.update(cx, |workspace, cx| {
            workspace.active_view = view;
            workspace.sidebar_visible = true;
            cx.notify();
        });
        cx.run_until_parked();
    };

    show(&workspace, cx, AppView::Calendar);
    assert!(shown(cx, "desktop-workspace-sidebar"));
    let bar = bounds(cx, "desktop-workspace-navigation");
    let plan = inside(cx, "desktop-day-plan");
    assert!(
        plan.top() >= bar.top() && plan.bottom() <= bar.bottom(),
        "Plan my day stays in the bar: {plan:?} {bar:?}"
    );
    inside(cx, "desktop-calendar-title");
    inside(cx, "desktop-calendar-new-event");

    show(&workspace, cx, AppView::Meetings);
    let title = inside(cx, "desktop-page-heading");
    assert!(
        title.size.width >= px(40.0) && title.bottom() <= bar.bottom(),
        "Meetings' title keeps its width in the bar: {title:?}"
    );

    show(&workspace, cx, AppView::Knowledge);
    inside(cx, "desktop-knowledge-new-document");

    workspace.update_in(cx, |workspace, window, cx| {
        let mut plan = KnowledgeDocument::new("Plan", "Body", 1);
        plan.id = "plan".into();
        workspace.knowledge_documents = vec![plan];
        workspace.select_knowledge_document("plan", window, cx);
    });
    cx.run_until_parked();
    inside(cx, "desktop-knowledge-save");

    show(&workspace, cx, AppView::Life);
    inside(cx, "desktop-life-title");
    inside(cx, "desktop-life-privacy-text");
    inside(cx, "desktop-life-agent-access");

    show(&workspace, cx, AppView::People);
    inside(cx, "desktop-page-title");
}

/// Web `grid-rows-6`: the month's six weeks share the window's height, so a
/// short window shows every week and clips each day's records instead of
/// scrolling the month.
#[gpui::test]
fn the_month_fits_its_six_weeks_in_a_short_window_like_web(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    cx.simulate_resize(size(px(640.0), px(480.0)));
    workspace.update(cx, |workspace, cx| {
        workspace.active_view = AppView::Calendar;
        workspace.calendar_mode = DesktopCalendarMode::Month;
        workspace.calendar_anchor = bruhs_time::Date::new(2026, 11, 16).expect("a valid date");
        cx.notify();
    });
    cx.run_until_parked();
    let month = bounds(cx, "desktop-calendar-month");
    assert!(month.bottom() <= px(480.0), "{month:?}");
    // November 2026 starts on a Sunday; its sixth week ends on December 12.
    let first = bounds(cx, "desktop-calendar-day-2026-11-01");
    let last = bounds(cx, "desktop-calendar-day-2026-12-12");
    assert!(
        last.bottom() <= month.bottom(),
        "the sixth week shows: {last:?}"
    );
    assert!(
        (f32::from(last.size.height) - f32::from(first.size.height)).abs() <= 1.0,
        "the weeks share the height: {first:?} {last:?}"
    );
}

/// Web Agent workflows: `lg:grid-cols-[minmax(0,1fr)_22rem]`, so the grants
/// sit beside the workflows from 1024px and under them below.
#[gpui::test]
fn agent_workflows_put_the_grants_beside_from_lg_like_web(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    workspace.update(cx, |workspace, cx| {
        workspace.active_view = AppView::Automations;
        cx.notify();
    });
    cx.simulate_resize(size(px(1000.0), px(1600.0)));
    cx.run_until_parked();
    let workflows = bounds(cx, "desktop-automation-workflows");
    let grants = bounds(cx, "desktop-automation-grants");
    assert!(
        grants.top() >= workflows.bottom(),
        "under the workflows below lg"
    );

    cx.simulate_resize(size(px(1100.0), px(1600.0)));
    cx.run_until_parked();
    let workflows = bounds(cx, "desktop-automation-workflows");
    let grants = bounds(cx, "desktop-automation-grants");
    assert!(grants.left() >= workflows.right(), "beside them from lg");
    assert_eq!(grants.size.width, px(352.0), "web 22rem");
}

/// Web Life: the summary cards are one column below `md` and three from it.
#[gpui::test]
fn life_summary_cards_take_three_columns_from_md_like_web(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace(cx);
    workspace.update(cx, |workspace, cx| {
        workspace.active_view = AppView::Life;
        workspace.sidebar_visible = true;
        cx.notify();
    });
    for (width, columns) in [(700.0, 1.0), (800.0, 3.0)] {
        cx.simulate_resize(size(px(width), px(900.0)));
        cx.run_until_parked();
        let grid = bounds(cx, "desktop-life-summary");
        let card = bounds(cx, "desktop-life-summary-Manual net worth");
        let share = f32::from(grid.size.width) / f32::from(card.size.width);
        assert!(
            (share - columns).abs() < 0.3,
            "{columns} column(s) at {width}px: grid {grid:?}, card {card:?}"
        );
    }
}
