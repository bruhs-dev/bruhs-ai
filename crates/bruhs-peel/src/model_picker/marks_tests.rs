use super::super::{browse::RAIL, runtime::RuntimeModelHost};
use crate::{appearance, chat};
use bruhs_models::{
    agent::AgentProvider,
    delivery::writer_catalog::WriterCatalog,
    runtime_models::{ModelChoice, RuntimeModels},
};
use peel::{Control, Input, Rgb, Rows, Session, View};
use std::{
    collections::{HashMap, HashSet},
    io,
    path::Path,
    sync::Arc,
};

const ACCENT: u32 = 0x33_66_cc;

struct Host;

fn choice(id: &str, label: &str, provider: AgentProvider) -> ModelChoice {
    ModelChoice {
        id: id.into(),
        label: label.into(),
        provider,
    }
}

impl RuntimeModelHost for Host {
    fn disabled(&self, _: &Path) -> io::Result<HashSet<AgentProvider>> {
        Ok(HashSet::new())
    }

    fn list(&self, provider: AgentProvider, _: &Path) -> RuntimeModels {
        let models = match provider {
            AgentProvider::Cursor => [("low", "Low"), ("medium", "Medium"), ("high", "High")]
                .map(|(id, name)| {
                    choice(
                        &format!("cursor/gpt-5.5-{id}"),
                        &format!("GPT-5.5 {name}"),
                        provider,
                    )
                })
                .into(),
            AgentProvider::Acp => vec![choice("acp/kiro/auto", "Kiro: auto", provider)],
            _ => Vec::new(),
        };
        RuntimeModels {
            models,
            error: None,
        }
    }

    fn accents(&self) -> HashMap<String, u32> {
        HashMap::from([("kiro".to_owned(), ACCENT)])
    }
}

struct Probe(Rows, usize);

impl peel::App for Probe {
    type Action = ();

    fn view(&self) -> View<()> {
        self.0
            .cell(self.1, appearance::theme())
            .expect("template cell")
    }

    fn update(&mut self, (): (), _: &mut peel::Context<()>) {}
}

fn window() -> (Session<crate::Sidebar>, bruhs_os::temp::TempDir) {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut model = chat::build(
        "Project".into(),
        Some(dir.path().to_string_lossy().into_owned()),
        "codex/gpt-5.5".into(),
        Box::new(|_| panic!("no turn")),
    );
    model.models.load = Some(Arc::new(|_| Ok(WriterCatalog::saved_model_metadata())));
    model.models.runtimes = Some(Arc::new(Host));
    let mut ui = Session::new(model, 1280., 740.);
    assert!(ui.input("model", Input::Activate));
    loop {
        let pending = ui.take_requests();
        if pending.is_empty() {
            break;
        }
        for request in pending {
            if let Some(done) = request.run() {
                ui.complete(done);
            }
        }
    }
    (ui, dir)
}

fn list(ui: &Session<crate::Sidebar>, key: &str) -> Rows {
    let Control::List { rows, .. } = &ui.node(key).unwrap().control else {
        panic!("{key} list")
    };
    rows.clone()
}

fn cell(rows: &Rows, label: &str) -> Session<Probe> {
    let index = rows
        .items()
        .iter()
        .position(|item| &*item.label == label)
        .unwrap_or_else(|| panic!("{label} row"));
    let height = f64::from(rows.cell_height_at(index).expect("template rows"));
    Session::new(Probe(rows.clone(), index), 270., height)
}

fn svg(probe: &Session<Probe>, key: &str) -> String {
    let Control::Label {
        style: Some(style), ..
    } = &probe.node(key).unwrap().control
    else {
        panic!("{key} image")
    };
    String::from_utf8_lossy(style.svg.expect("svg mark")).into_owned()
}

fn fill_under(probe: &Session<Probe>, key: &str) -> Option<Rgb> {
    let bounds = probe.node(key).unwrap().bounds;
    probe
        .backgrounds()
        .iter()
        .find(|fill| fill.bounds == bounds)
        .map(|fill| fill.color)
}

fn persimmon() -> Rgb {
    Rgb::from_hex(appearance::prose().palette.accent[3])
}

#[test]
fn provider_rail_draws_marks_names_them_in_tooltips_and_bars_the_open_tab() {
    let (ui, _dir) = window();
    let rail = list(&ui, RAIL);
    assert!(rail.tooltips());
    assert!(rail.full_width_cells());
    assert_eq!(rail.cell_height(), Some(38));
    assert_eq!(&*rail.items()[0].label, "Favorites");
    assert_eq!(
        rail.cell_height_at(0),
        Some(42),
        "GPUI's 41pt button and rule"
    );
    assert_eq!(rail.cell_height_at(1), Some(38));
    let favorites = cell(&rail, "Favorites");
    let dividers: Vec<_> = favorites
        .backgrounds()
        .iter()
        .filter(|fill| fill.bounds.width == 28. && fill.bounds.height == 1.)
        .collect();
    assert_eq!(dividers.len(), 1);
    assert_eq!(dividers[0].bounds.y, 41.);
    let surface = appearance::controls().modal_surface();
    assert_eq!(dividers[0].color, appearance::card_ring(surface));
    let star = favorites.node("rail-mark").unwrap().bounds;
    assert_eq!(star.y + star.height / 2., 20.5);
    let open = rail.items().iter().find(|item| item.emphasized).unwrap();
    assert_eq!(&*open.label, "OpenAI Codex");
    let codex = cell(&rail, "OpenAI Codex");
    assert!(codex.node("rail-mark").is_some());
    let bars = |probe: &Session<Probe>| {
        probe
            .backgrounds()
            .iter()
            .filter(|fill| {
                fill.color == persimmon() && fill.bounds.width == 3. && fill.bounds.height == 20.
            })
            .count()
    };
    assert_eq!(bars(&codex), 1);
    let mark = codex.node("rail-mark").unwrap().bounds;
    assert!(mark.x > 0. && mark.y > 0., "{mark:?}");
    let kiro = cell(&rail, "Kiro");
    assert_eq!(bars(&kiro), 0);
    assert!(svg(&kiro, "rail-mark").contains("#3366CC"));
    let claude = cell(
        &rail,
        bruhs_models::runtime_models::provider_label(AgentProvider::Claude),
    );
    assert_eq!(
        svg(&claude, "rail-mark").as_bytes(),
        appearance::claude_mark_in_link_color()
    );
}

#[test]
fn cursor_inline_effort_selects_the_exact_variant_without_opening_the_row() {
    let (mut ui, _dir) = window();
    let tab = list(&ui, RAIL)
        .items()
        .iter()
        .find(|item| &*item.label == "Cursor")
        .unwrap()
        .id;
    assert!(ui.input(RAIL, Input::Open(tab)));
    let models = list(&ui, "models");
    let group = models
        .items()
        .iter()
        .find(|item| &*item.label == "GPT-5.5")
        .unwrap();
    let commands = group.commands.as_deref().unwrap_or_default();
    let high = commands
        .iter()
        .find(|command| command.label == "High")
        .expect("Cursor High must be actionable directly on the grouped model row");
    assert!(models.buttons().iter().any(|button| button.key == high.key));
    assert_eq!(
        commands
            .iter()
            .map(|c| c.label.as_ref())
            .collect::<Vec<_>>(),
        ["Low", "Medium", "High"]
    );
    let other = models
        .items()
        .iter()
        .find(|item| &*item.label == "Cursor default")
        .unwrap();
    assert!(!ui.input("models", Input::ContextMenu(other.id, high.key)));
    assert!(ui.input("models", Input::ContextMenu(group.id, high.key)));
    assert_eq!(
        ui.model().threads[&ui.model().current].model.id,
        "cursor/gpt-5.5-high"
    );
    let options = list(&ui, "model-options");
    let chosen = options
        .items()
        .iter()
        .find(|item| &*item.label == "High")
        .unwrap();
    assert_eq!(chosen.trailing.as_deref(), Some("✓"));
    assert_eq!(ui.node("model-options").unwrap().selected, Some(chosen.id));
    assert!(!ui.input("models", Input::ContextMenu(group.id, commands[0].key)));
}

#[test]
fn cursor_search_routes_only_visible_efforts_and_keeps_keyboard_selection() {
    let (mut ui, _dir) = window();
    assert!(ui.input("model-query", Input::Edit("cursor".into())));
    assert!(ui.node(RAIL).is_none());
    let models = list(&ui, "models");
    let group = models
        .items()
        .iter()
        .find(|item| &*item.label == "GPT-5.5")
        .unwrap();
    let medium = group
        .commands
        .as_deref()
        .unwrap()
        .iter()
        .find(|c| c.label == "Medium")
        .unwrap();
    assert!(ui.input("models", Input::ContextMenu(group.id, medium.key)));
    assert!(ui.node(RAIL).is_none());
    assert_eq!(ui.take_focus(), Some("model-options"));
    let models = list(&ui, "models");
    let selected = ui.node("models").unwrap().selected.unwrap();
    assert_eq!(
        &*models.items()[models.position(selected).unwrap()].label,
        "GPT-5.5"
    );
    assert!(ui.input("model-query", Input::Activate));
    assert_eq!(
        ui.model().threads[&ui.model().current].model.id,
        "cursor/gpt-5.5-medium"
    );
    assert!(ui.input("model-query", Input::Edit("cursor gpt-5.5 low".into())));
    let models = list(&ui, "models");
    assert_eq!(models.items().len(), 1);
    assert!(models.buttons().is_empty());
    let low = &models.items()[0];
    assert!(low.commands.is_none());
    assert_eq!(low.trailing.as_deref(), Some("Low"));
    assert!(!ui.input("models", Input::ContextMenu(low.id, medium.key)));
    assert!(ui.input("model-query", Input::Activate));
    assert_eq!(
        ui.model().threads[&ui.model().current].model.id,
        "cursor/gpt-5.5-low"
    );
}

#[test]
fn compact_cursor_effort_menu_shows_the_chosen_effort_and_keeps_the_model_title() {
    let (mut ui, _dir) = window();
    ui.resize(320., 650.);
    let tab = list(&ui, RAIL)
        .items()
        .iter()
        .find(|item| &*item.label == "Cursor")
        .unwrap()
        .id;
    assert!(ui.input(RAIL, Input::Open(tab)));
    let models = list(&ui, "models");
    assert!(models.buttons().is_empty());
    let index = models
        .items()
        .iter()
        .position(|item| &*item.label == "GPT-5.5")
        .unwrap();
    let item = &models.items()[index];
    assert!(item.display_text(", ").contains("Low, Medium, High"));
    let row = cell(&models, "GPT-5.5");
    assert_eq!(
        row.node("model-effort-menu").unwrap().control.name(),
        "Effort ▾"
    );
    assert!(row.node("model-current").is_none());
    let selection = super::chosen();
    assert_ne!(fill_under(&row, "model-effort-menu"), Some(selection));
    let medium = item.commands.as_deref().unwrap()[1].key;
    assert!(ui.input("models", Input::ContextMenu(item.id, medium)));
    let models = list(&ui, "models");
    assert!(models.items()[index]
        .display_text(", ")
        .contains("Medium selected"));
    let width = ui.node("models").unwrap().bounds.width;
    let row = Session::new(Probe(models, index), width - 14., 34.);
    let name = row.node("model-name").unwrap().bounds;
    let menu = row.node("model-effort-menu").unwrap();
    assert!(name.width > 0. && name.x + name.width <= menu.bounds.x);
    assert!(menu.bounds.x + menu.bounds.width <= width);
    assert_eq!(menu.control.name(), "Medium ▾");
    assert_eq!(fill_under(&row, "model-effort-menu"), Some(selection));
    assert!(row.node("model-current").is_some());
    ui.resize(1280., 740.);
    let models = list(&ui, "models");
    assert_eq!(models.buttons().len(), 3);
    let item = &models.items()[index];
    assert_eq!(item.commands.as_deref().unwrap()[1].label, "✓ Medium");
    assert!(ui.input("models", Input::Open(item.id)));
    assert_eq!(
        ui.model().threads[&ui.model().current].model.id,
        "cursor/gpt-5.5-medium"
    );
}

#[test]
fn acp_models_show_their_instance_colour_in_the_list_and_the_composer() {
    let (mut ui, _dir) = window();
    let tab = list(&ui, RAIL)
        .items()
        .iter()
        .find(|item| &*item.label == "Kiro")
        .unwrap()
        .id;
    assert!(ui.input(RAIL, Input::Open(tab)));
    let models = list(&ui, "models");
    let row = cell(&models, "Kiro: auto");
    assert!(svg(&row, "model-mark").contains("#3366CC"));
    let id = models.items()[0].id;
    assert!(ui.input("models", Input::Open(id)));
    assert!(ui.input("close-model", Input::Activate));
    let Control::Button {
        style: Some(style), ..
    } = &ui.node("model").unwrap().control
    else {
        panic!("model chip")
    };
    assert!(String::from_utf8_lossy(style.svg.unwrap()).contains("#3366CC"));
    assert_eq!(style.svg_size, Some(12));
}

#[test]
fn tint_recolours_fills_and_current_colour_but_keeps_unfilled_shapes() {
    let svg = br##"<svg><path fill="#000" stroke="currentColor"/><path fill="none"/></svg>"##;
    assert_eq!(
        super::tint(svg, Rgb(0x12, 0x34, 0x56)),
        r##"<svg><path fill="#123456" stroke="#123456"/><path fill="none"/></svg>"##
    );
}

#[cfg(target_os = "macos")]
#[test]
fn wide_inline_efforts_keep_the_compact_model_template() {
    let (mut ui, _dir) = window();
    let tab = list(&ui, RAIL)
        .items()
        .iter()
        .find(|item| &*item.label == "Cursor")
        .unwrap()
        .id;
    assert!(ui.input(RAIL, Input::Open(tab)));
    let models = list(&ui, "models");
    assert!(!models.buttons().is_empty());
    assert_eq!(
        models.cell_height(),
        Some(34),
        "Wide inline model choices lost their compact row template"
    );
    let row = cell(&models, "GPT-5.5");
    assert_eq!(row.node("model-name").unwrap().control.name(), "GPT-5.5");
    assert!(row.node("model-mark").is_some());
    assert!(row.node("model-effort-menu").is_none());
    assert_eq!(row.node("model-shortcut").unwrap().control.name(), "⌘2");
}

#[cfg(target_os = "macos")]
#[test]
fn mac_model_picker_tracks_the_composer_button_across_resize() {
    let (mut ui, _dir) = window();
    assert!(ui.dismiss_dialog());
    let sizes = [(1280., 740.), (1500., 950.), (960., 780.)];
    let anchors = sizes.map(|(width, height)| {
        ui.resize(width, height);
        ui.node("model").unwrap().bounds
    });
    ui.resize(sizes[0].0, sizes[0].1);
    assert!(ui.input("model", Input::Activate));
    loop {
        let pending = ui.take_requests();
        if pending.is_empty() {
            break;
        }
        for request in pending {
            if let Some(done) = request.run() {
                ui.complete(done);
            }
        }
    }
    for ((width, height), anchor) in sizes.into_iter().zip(anchors) {
        ui.resize(width, height);
        let dialog = ui.dialog_bounds().unwrap();
        assert!(
            (dialog.x + dialog.width - anchor.x - anchor.width).abs() < 1.,
            "Model picker should end at the model button, got {dialog:?} over {anchor:?}"
        );
        assert!(dialog.y >= 48. && dialog.y + dialog.height <= anchor.y - 8.);
        assert!(ui.node("model-query").unwrap().bounds.height >= 28.);
    }
    ui.resize(340., 470.);
    let dialog = ui.dialog_bounds().unwrap();
    assert!(dialog.x >= 0. && dialog.x + dialog.width <= 340.);
    assert!(dialog.y >= 0. && dialog.y + dialog.height <= 470.);
    assert!(ui.node("models").unwrap().bounds.height >= 34.);
    assert!(ui.input("close-model", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
}
