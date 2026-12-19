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
fn cursor_variants_show_as_chips_and_fill_the_chosen_effort() {
    let (mut ui, _dir) = window();
    let tab = list(&ui, RAIL)
        .items()
        .iter()
        .find(|item| &*item.label == "Cursor")
        .unwrap()
        .id;
    assert!(ui.input(RAIL, Input::Open(tab)));
    let models = list(&ui, "models");
    let row = cell(&models, "GPT-5.5");
    assert!(row.node("model-name").unwrap().bounds.width >= 60.);
    let chips: Vec<_> = ["model-variant-0", "model-variant-1", "model-variant-2"]
        .into_iter()
        .map(|key| row.node(key).unwrap().control.name().to_owned())
        .collect();
    assert_eq!(chips, ["Low", "Medium", "High"]);
    assert!(row.node("model-variant-3").is_none());
    assert!(row.node("model-current").is_none());
    let selection = super::chosen();
    assert_ne!(fill_under(&row, "model-variant-0"), Some(selection));
    let id = models
        .items()
        .iter()
        .find(|item| &*item.label == "GPT-5.5")
        .unwrap()
        .id;
    assert!(ui.input("models", Input::Open(id)));
    let models = list(&ui, "models");
    let row = cell(&models, "GPT-5.5");
    assert_eq!(fill_under(&row, "model-variant-0"), Some(selection));
    assert_ne!(fill_under(&row, "model-variant-1"), Some(selection));
    assert!(row.node("model-current").is_some());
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
