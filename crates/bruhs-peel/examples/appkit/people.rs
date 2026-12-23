use super::{
    creation::{capture, replace, row_name, type_field},
    mac::{
        control, draft, enter, find_control, press, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_models::{people_copy, PersonProfile, RelationshipProfile};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    PeopleHost, PersonChange,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSEventModifierFlags as Mod, NSTableView, NSTextField};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

const DRAFT: &str = "Draft for Monday";
struct LocalPeople;
impl PeopleHost for LocalPeople {
    fn change(
        &self,
        before: &PersonProfile,
        change: &PersonChange,
    ) -> Result<PersonProfile, &'static str> {
        let mut profile = before.clone();
        match change {
            PersonChange::Merge(target) => {
                assert_eq!(before.id, "renee");
                assert_eq!(target.id, "orchard");
                profile = target.as_ref().clone();
                profile.tracked &= before.tracked;
                profile.observations.extend_from_slice(&before.observations);
                profile.aliases.push(before.display_name.clone());
                profile.aliases.extend(before.aliases.clone());
            }
            PersonChange::Rename(value) => {
                assert_eq!(before.id, "orchard");
                profile.display_name = value.clone();
            }
            _ => panic!("unrequested change"),
        }
        profile.updated_at += 1;
        Ok(profile)
    }
}

struct Scene {
    root: bruhs_os::temp::TempDir,
    dir: PathBuf,
    deadline: Instant,
}

impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let ready = [
            "draft",
            "people-search",
            "people-list",
            "people-merge",
            "people-merge-search",
            "people-merge-list",
            "people-review",
            "people-merge-search",
            "people-review",
            "people-identity",
            "people-name",
            "knowledge-save",
            "people-contact",
            "contact-company",
            "people-back",
            "people-search",
            "people-list",
            "people-contact",
            "contact-company",
            "people-back",
            "people-related-list",
            "meeting-summary",
            "meeting-follow-ups",
            "meeting-history",
            "people-profile",
            "draft",
        ];
        if find_control(w, ready[step]).is_none()
            || matches!(step, 9 | 12 | 14 | 19) && find_control(w, "knowledge-saving").is_some()
        {
            return Some(step);
        }
        let snap = |key| capture(w, &self.dir, key);
        let choose = |key: &str, name: &str| {
            let rows = control(w, key)
                .downcast::<NSTableView>()
                .expect("people table");
            assert_eq!(rows.numberOfRows(), 1);
            assert!(row_name(&rows, 0).contains(name));
            assert!(w.makeFirstResponder(Some(&rows)));
            enter(w);
        };
        match step {
            0 => {
                let editor = draft(w);
                assert!(w.makeFirstResponder(Some(&editor)));
                replace(&editor, DRAFT);
                assert!(shortcut(w, "k", 40, false));
                type_field(w, "command-query", "Search commands and threads", "People");
                enter(w);
            }
            1 => {
                snap("directory");
                type_field(w, "people-search", people_copy::SEARCH_PLACEHOLDER, "Renée");
            }
            2 => {
                snap("search");
                choose("people-list", "Renée");
            }
            3 => press(w, "people-merge"),
            4 => type_field(
                w,
                "people-merge-search",
                people_copy::SEARCH_PLACEHOLDER,
                "ZÜR",
            ),
            5 => {
                snap("duplicates");
                choose("people-merge-list", "Orchard");
            }
            6 => {
                let cancel = control(w, "knowledge-cancel");
                assert!(w.firstResponder().as_deref() == Some(&*cancel));
                snap("review");
                press(w, "people-change-selection");
            }
            7 => choose("people-merge-list", "Orchard"),
            8 => press(w, "knowledge-save"),
            9 => {
                snap("merged");
                press(w, "people-identity");
            }
            10 => type_field(w, "people-name", "Display name", "Renée James"),
            11 => {
                snap("rename");
                press(w, "knowledge-save");
            }
            12 => press(w, "people-contact"),
            13 => {
                type_field(w, "contact-company", "Company", "Orchard Studio");
                press(w, "knowledge-save");
            }
            14 => press(w, "people-back"),
            15 => {
                let field = control(w, "people-search")
                    .downcast::<NSTextField>()
                    .expect("people search field");
                assert!(w.makeFirstResponder(Some(&field)));
                type_field(w, "people-search", people_copy::SEARCH_PLACEHOLDER, "RJ-12");
            }
            16 => choose("people-list", "Renée James"),
            17 => {
                snap("reopened");
                press(w, "people-contact");
            }
            18 => {
                let company = control(w, "contact-company")
                    .downcast::<NSTextField>()
                    .expect("contact company");
                assert_eq!(company.stringValue().to_string(), "Orchard Studio");
                send_key(w, "\u{1b}", 53, Mod::empty());
            }
            19 => press(w, "people-related"),
            20 => {
                snap("related");
                choose("people-related-list", "Garden review");
            }
            21 => press(w, "meeting-summary-close"),
            22 => press(w, "meeting-follow-ups"),
            23 => {
                let rows = control(w, "meeting-history")
                    .downcast::<NSTableView>()
                    .expect("follow-up results");
                assert_eq!(rows.numberOfRows(), 1);
                assert!(w.makeFirstResponder(Some(&rows)));
                enter(w);
            }
            24 => {
                snap("follow-up");
                press(w, "library-chat");
            }
            25 => {
                let data: serde_json::Value = serde_json::from_slice(
                    &fs::read(self.root.path().join("desktop.json")).expect("read saved contacts"),
                )
                .expect("decode saved contacts");
                assert_eq!(
                    data["people_cache"]["merge_archives"]["renee"]["target_id"],
                    "orchard"
                );
                assert_eq!(data["relationships"][0]["person_id"], "orchard");
                assert_eq!(data["relationships"][0]["company"], "Orchard Studio");
                assert_eq!(draft(w).string().to_string(), DRAFT);
                assert!(w.firstResponder().as_deref() == Some(&*draft(w)));
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }

    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(Instant::now() < self.deadline, "People stalled at {step}");
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(125)).expect("fixture interval"),
                    move || self.drive(next),
                )
                .expect("schedule People");
            return;
        }
        drop(self);
        if result.is_ok() {
            println!("AppKit People passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let path = root.path().join("desktop.json");
    fs::create_dir_all(&dir)?;
    let now = bruhs_models::EpochMs::now();
    let mut meeting = bruhs_models::Meeting::new("Garden review", now.as_f64());
    meeting.id = "review".into();
    let source = PersonProfile {
        observations: vec![bruhs_models::PersonObservation {
            at_meeting_id: meeting.id.clone(),
            kind: bruhs_models::ObservationKind::ActionItemOwner,
            text: "Send the revised timeline".into(),
            created_at: now.as_millis(),
        }],
        id: "renee".into(),
        aliases: vec!["RJ-12".into()],
        tracked: false,
        ..PersonProfile::new("Renée")
    };
    let other = PersonProfile {
        id: "design".into(),
        aliases: vec!["Design".into()],
        ..PersonProfile::new("R. James")
    };
    let target = PersonProfile {
        id: "orchard".into(),
        aliases: vec!["Zürich".into()],
        ..PersonProfile::new("R. James")
    };
    let mut company = RelationshipProfile::new("orchard", 1);
    company.company = "Orchard".into();
    company.role = "Project lead".into();
    let mut profile = RelationshipProfile::new("renee", 1);
    profile.email = "renee@example.invalid".into();
    let mut reminder = bruhs_models::RelationshipItem::new(
        bruhs_models::RelationshipItemKind::Reminder,
        "Confirm the planting date",
        1,
    );
    reminder.due_at_ms = Some(2);
    profile.items.push(reminder);
    fs::write(
        &path,
        serde_json::to_vec(
            &serde_json::json!({"meeting_cache":{"records":{"review":meeting}},"people_cache":{"records":[other,source,target]},"relationships":[company,profile]}),
        )?,
    )?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(path)
        .with_people(LocalPeople);
    let model = desktop_with_files(
        None,
        Some(root.path()),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        Scene {
            root,
            dir,
            deadline: Instant::now() + Duration::from_secs(16),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1280, 820, model)
}
