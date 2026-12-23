use super::mac::{
    control, enter, find_control, press, save_window, schedule_driver, send_key, test_window,
};
use bruhs_models::{
    connections::ServiceProvider::Outlook,
    mail::{connected_mail_card, MailStreamEvent, MailThreadRow, MailboxRevision},
};
use bruhs_peel::chat::{
    desktop_with_files, mail, DesktopServices, FileStore, InboxData, InboxRequest, InboxService,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSButton, NSEventModifierFlags as Mod, NSTableView, NSTextField, NSTextView};
use objc2_foundation::{NSIndexSet, NSPoint};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc, Mutex,
    },
    task::{Poll, Waker},
    time::Duration,
};

#[path = "inbox_split/data.rs"]
mod data;

#[derive(Default)]
struct Mail {
    above: AtomicI64,
    delivered: AtomicI64,
    waiting: Mutex<Option<Waker>>,
}

impl Mail {
    fn arrive(&self, count: i64) {
        self.above.store(count, Ordering::SeqCst);
        let waker = self
            .waiting
            .lock()
            .expect("fixture")
            .take()
            .expect("subscribed");
        waker.wake();
    }

    async fn next(self: Arc<Self>) -> Option<Vec<mail::Update>> {
        std::future::poll_fn(move |cx| {
            let count = self.above.load(Ordering::SeqCst);
            if self.delivered.swap(count, Ordering::SeqCst) == count {
                self.waiting
                    .lock()
                    .expect("fixture")
                    .replace(cx.waker().clone());
                return Poll::Pending;
            }
            Poll::Ready(Some(vec![mail::Update::Event(
                MailStreamEvent::MailboxChanged(MailboxRevision {
                    mailbox_id: "saved".into(),
                    revision: count + 1,
                }),
            )]))
        })
        .await
    }

    fn get(&self, request: InboxRequest) -> InboxData {
        let added = self.above.load(Ordering::SeqCst);
        let mut result = InboxData::default();
        match request {
            InboxRequest::Mailboxes | InboxRequest::MailCounts => {
                let mut snapshot = data::accounts(added);
                if added >= 4 {
                    let mut account = snapshot.mailboxes[0].clone();
                    account.mailbox_id = "office".into();
                    account.provider = Outlook;
                    account.threads = 101;
                    account.account_label = "office@example.test".into();
                    snapshot.mailboxes.push(account);
                }
                result.mailboxes = Some(Arc::new(snapshot))
            }
            InboxRequest::Browse { mailbox, page, .. } if mailbox == "office" => {
                let mut response = data::rows(0);
                response.mailbox_id = mailbox;
                response.page = page;
                response.total_matches = 101;
                let range = if page == 0 { 0..100 } else { 100..101 };
                response.rows = range
                    .map(|id| {
                        let thread = office_thread(id);
                        MailThreadRow {
                            external_id: id.to_string(),
                            card: connected_mail_card(&thread.conversation, &thread.connected_mail),
                        }
                    })
                    .collect();
                result.page = Some(Arc::new(response));
            }
            InboxRequest::Thread {
                mailbox, external, ..
            } if mailbox == "office" => {
                result.thread = Some(Arc::new(office_thread(
                    external.parse().expect("Outlook thread"),
                )))
            }
            InboxRequest::Browse { .. } => result.page = Some(Arc::new(data::rows(added))),
            InboxRequest::Thread { external, .. } => {
                result.thread = Some(Arc::new(data::thread(external.parse().expect("thread id"))))
            }
            _ => panic!("Unexpected request in saved mailbox"),
        }
        result
    }
}

fn office_thread(id: i64) -> bruhs_models::mail::ConnectedMailThread {
    let mut thread = data::thread(id);
    thread.connected_mail.provider = Outlook;
    thread.connected_mail.mailbox_id = "office".into();
    thread.conversation.subject = format!("Quarterly review {id}");
    thread
}

pub fn run(folder: PathBuf) -> std::io::Result<()> {
    let mail = Arc::new(Mail::default());
    let events = mail.clone();
    let read = mail.clone();
    let service = InboxService::new(move |request| std::future::ready(read.get(request)))
        .with_mail_events(move || {
            let events = events.clone();
            move || events.clone().next()
        });
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(folder.join("synthetic-accounts.json"))
        .with_inbox(service);
    let model = desktop_with_files(
        None,
        None,
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| panic!("Unexpected submission"),
    )?;
    schedule_driver(true, move || step(0, folder, mail, 0.));
    peel::run("Peel checks", 1280, 900, model)
}

fn offset(table: &NSTableView, id: isize) -> f64 {
    table.rectOfRow(id).origin.y - table.visibleRect().origin.y
}

fn step(n: usize, folder: PathBuf, mail: Arc<Mail>, anchor: f64) {
    let delay = DispatchTime::try_from(Duration::from_millis(250)).expect("delay");
    DispatchQueue::main()
        .after(delay, move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                exercise(n, &folder, &mail, anchor)
            }));
            let Ok(measured) = result else {
                std::process::exit(1);
            };
            if n == 16 {
                std::process::exit(0);
            }
            step(n + 1, folder, mail, measured);
        })
        .expect("schedule mail");
}

fn exercise(n: usize, folder: &std::path::Path, mail: &Mail, anchor: f64) -> f64 {
    let mut measured = anchor;
    let window = test_window();
    let rows = || {
        control(&window, "mail-threads")
            .downcast::<NSTableView>()
            .expect("threads")
    };
    let reader = || {
        control(&window, "mail-body")
            .downcast::<NSTextView>()
            .expect("reader")
    };
    let check = |id| {
        let table = rows();
        let y = offset(&table, id);
        assert!((y - anchor).abs() <= 1., "row moved from {anchor} to {y}");
        assert_eq!(table.selectedRow(), id);
        assert!(window.firstResponder().as_deref() == Some(&*table));
    };
    if n == 1 {
        press(&window, "local-connected");
        return anchor;
    }
    match n.saturating_sub(1) {
        0 => {
            press(&window, "apps");
            let apps = control(&window, "apps-list")
                .downcast::<NSTableView>()
                .expect("Apps");
            let index = (0..apps.numberOfRows())
                .find(|row| {
                    apps.viewAtColumn_row_makeIfNecessary(0, *row, true)
                        .expect("App")
                        .subviews()
                        .iter()
                        .any(|view| {
                            view.downcast_ref::<NSTextField>()
                                .is_some_and(|text| text.stringValue().to_string() == "Inbox")
                        })
                })
                .expect("Inbox");
            apps.selectRowIndexes_byExtendingSelection(
                &NSIndexSet::indexSetWithIndex(index.try_into().expect("app row")),
                false,
            );
            enter(&window);
        }
        1 => {
            let table = rows();
            assert_eq!(table.numberOfRows(), 60);
            assert!(window.makeFirstResponder(Some(&table)));
            table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(20), false);
            table.scrollPoint(table.rectOfRow(18).origin);
            measured = offset(&table, 20);
            assert!(
                measured > 100. && measured < 230.,
                "scroll anchor {measured}"
            );
            enter(&window);
        }
        2 => {
            check(20);
            assert!(reader().string().to_string().contains("Review 20.1."));
            save_window(&window, &folder.join("mail-split.png"));
            mail.arrive(2);
        }
        3 => {
            check(22);
            let list = rows();
            assert!(
                list.visibleRect().size.height >= 540.,
                "Six complete cards should fit in this window"
            );
            assert!((list.rectOfRow(23).origin.y - list.rectOfRow(22).origin.y - 90.).abs() <= 0.5);
            let marker = control(&window, "mail-new-above")
                .downcast::<NSButton>()
                .expect("marker");
            assert_eq!(marker.title().to_string(), "2 new");
            assert_eq!(
                objc2_app_kit::NSAccessibility::accessibilityLabel(&*marker)
                    .expect("label")
                    .to_string(),
                "Show 2 new conversations above"
            );
            save_window(&window, &folder.join("mail-arrivals.png"));
            let frame = marker.convertRect_toView(marker.bounds(), None);
            let center = NSPoint::new(
                frame.origin.x + frame.size.width / 2.,
                frame.origin.y + frame.size.height / 2.,
            );
            let hit = window
                .contentView()
                .expect("window")
                .hitTest(center)
                .expect("marker click");
            assert!(hit.isDescendantOf(&marker), "Marker click hit the table");
            reader().scrollPoint(NSPoint::new(0., 180.));
            assert!(reader().visibleRect().origin.y > 100.);
            check(22);
            send_key(&window, "\t", 48, Mod::empty());
            assert_eq!(rows().selectedRow(), 23, "Tab left the split list");
            send_key(&window, "\t", 48, Mod::Shift);
            check(22);
            send_key(&window, "\u{f701}", 125, Mod::Function);
            enter(&window);
        }
        4 => {
            assert_eq!(rows().selectedRow(), 23);
            assert!(reader().string().to_string().contains("Review 21.1."));
            assert!(reader().visibleRect().origin.y <= 1.);
            press(&window, "mail-new-above");
        }
        5 => {
            assert!(rows().visibleRect().origin.y <= 1.);
            assert!(find_control(&window, "mail-new-above").is_none());
            assert!(reader().string().to_string().contains("Review 21.1."));
            let table = rows();
            table.scrollPoint(table.rectOfRow(20).origin);
            mail.arrive(3);
        }
        6 => {
            let marker = control(&window, "mail-new-above")
                .downcast::<NSButton>()
                .expect("second marker");
            assert_eq!(marker.title().to_string(), "1 new");
            rows().scrollPoint(NSPoint::new(0., 0.));
        }
        7 => {
            assert!(
                find_control(&window, "mail-new-above").is_none(),
                "Scrolling to the top did not reset the marker"
            );
            let table = rows();
            table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(20), false);
            table.scrollPoint(NSPoint::new(0., 0.));
            assert!(table.visibleRect().origin.y <= 1.);
            mail.arrive(4);
        }
        8 => {
            assert!(find_control(&window, "mail-new-above").is_none());
            assert!(
                rows().visibleRect().origin.y <= 1.,
                "Top of inbox jumped to an offscreen selection"
            );
            press(&window, "mail-refresh");
        }
        9 => {
            let key = control(&window, "mail-account-2")
                .downcast::<NSButton>()
                .expect("Outlook");
            let label = objc2_app_kit::NSAccessibility::accessibilityLabel(&*key)
                .expect("account name")
                .to_string();
            assert!(label.contains("Outlook") && label.contains("101 threads"));
            press(&window, "mail-account-2");
        }
        10 => {
            assert_eq!(rows().numberOfRows(), 100);
            press(&window, "mail-folder-unread");
        }
        11 => {
            let folder_button = control(&window, "mail-folder-unread")
                .downcast::<NSButton>()
                .expect("Unread");
            assert_eq!(
                objc2_app_kit::NSAccessibility::accessibilityLabel(&*folder_button)
                    .expect("folder")
                    .to_string(),
                "Unread, selected"
            );
            save_window(&window, &folder.join("mail-accounts.png"));
            assert!(
                rows().visibleRect().origin.y <= 1.,
                "Switching folders held the previous mailbox offset"
            );
            press(&window, "mail-next");
        }
        12 => {
            let table = rows();
            assert_eq!(table.numberOfRows(), 1);
            assert!(window.makeFirstResponder(Some(&table)));
            enter(&window);
        }
        13 => {
            assert!(reader().string().to_string().contains("Review 100.1."));
            assert_eq!(rows().selectedRow(), 0);
            save_window(&window, &folder.join("mail-outlook.png"));
            press(&window, "mail-previous");
        }
        14 => {
            assert_eq!(rows().numberOfRows(), 100);
            press(&window, "mail-account-1");
        }
        _ => {
            assert_eq!(rows().numberOfRows(), 64);
            println!(
                "AppKit saved Outlook and Gmail switches, folders, pagination and reader passed"
            );
            println!("AppKit split mail passed with keyboard focus and the anchor at {anchor} pt through two insertions");
        }
    }
    measured
}
