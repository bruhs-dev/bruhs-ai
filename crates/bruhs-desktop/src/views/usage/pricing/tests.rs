use super::*;
use ::core::prelude::v1::test;
use bruhs_models::logic::usage_prices::batch::PriceRows;
use std::collections::BTreeSet;

fn with_empty_prices(_: &mut Window, cx: &mut Context<'_, UsageWindow>) -> UsageWindow {
    let mut usage = UsageWindow::new(cx);
    let mut batch = Batch {
        names: vec![LOCAL.into(), "studio".into()],
        selected: BTreeSet::from([0]),
        ..Default::default()
    };
    batch.loaded(0, PriceRows::new());
    usage.prices = Some(PricePage {
        targets: vec![PriceTarget::Local],
        batch,
        back_focus: cx.focus_handle().tab_stop(true),
        target_focus: cx.focus_handle().tab_stop(true),
        scroll: ScrollHandle::new(),
        request: None,
        form: None,
        choosing_targets: false,
        loading: false,
        saving: false,
        error: None,
    });
    usage
}

#[gpui::test]
fn pricing_follows_the_environment_filter_and_keeps_set_price_local(cx: &mut TestAppContext) {
    let usage = cx.update(|cx| {
        cx.new(|cx| {
            let mut view = UsageWindow::new(cx);
            view.view = View::Cost;
            view.selected_environments = Some(vec!["Fixture environment".into()]);
            view
        })
    });
    usage.read_with(cx, |view, _| {
        assert_eq!(
            view.pricing_scope(false),
            Some(vec!["Fixture environment".into()])
        );
        assert_eq!(view.pricing_scope(true), Some(vec![LOCAL.into()]));
    });
    let (selection, error) =
        initial_selection(&[PriceTarget::Local], Some(&["Fixture environment".into()]));
    assert!(selection.is_empty());
    assert!(error.is_some());
    let (selection, error) = initial_selection(&[PriceTarget::Local], Some(&[]));
    assert!(selection.is_empty());
    assert!(error.is_none());
}

#[gpui::test]
fn pricing_reveals_a_focused_rate_in_a_short_window(cx: &mut TestAppContext) {
    cx.update(bruhs_ui::init);
    let (usage, visual) = cx.add_window_view(with_empty_prices);
    visual.simulate_resize(size(px(640.), px(480.)));
    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    usage.update_in(visual, |view, window, cx| {
        view.edit_price_row(Some("codex/fixture".into()), window, cx);
        view.choose_price_source(PriceSource::Rates, cx);
    });
    visual.run_until_parked();
    usage.read_with(visual, |view, _| {
        let scroll = &view.prices.as_ref().unwrap().scroll;
        let section = scroll.bounds_for_item(4).expect("Fast rate section");
        assert!(
            section.bottom() > scroll.bounds().bottom(),
            "the fixture should overflow: {section:?} in {:?}",
            scroll.bounds()
        );
    });
    usage.update_in(visual, |view, window, cx| {
        let page = view.prices.as_ref().unwrap();
        let field = &page.form.as_ref().unwrap().rates[1][3];
        field.update(cx, |state, cx| state.focus(window, cx));
    });
    visual.run_until_parked();
    assert!(usage.read_with(visual, |view, _| {
        view.prices.as_ref().unwrap().scroll.offset().y < Pixels::ZERO
    }));
}

#[gpui::test]
fn pricing_keeps_multiple_staged_models_separate_from_saved_rows(cx: &mut TestAppContext) {
    cx.update(bruhs_ui::init);
    let (usage, visual) = cx.add_window_view(with_empty_prices);
    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    for (id, source, alias) in [
        ("codex/canonical", "usage-price-source-rates", ""),
        (
            "codex/preview",
            "usage-price-source-alias",
            "codex/canonical",
        ),
    ] {
        let add = visual.debug_bounds("usage-price-add").unwrap().center();
        visual.simulate_click(add, Modifiers::default());
        visual.run_until_parked();
        let choice = visual.debug_bounds(source).expect(source).center();
        visual.simulate_click(choice, Modifiers::default());
        visual.run_until_parked();
        usage.update_in(visual, |view, window, cx| {
            let form = view.prices.as_ref().unwrap().form.as_ref().unwrap();
            for (field, value) in [
                (&form.model, id),
                (&form.rates[0][0], "3"),
                (&form.rates[0][1], "4"),
                (&form.rates[0][2], "0.3"),
                (&form.rates[0][3], "0"),
                (&form.alias, alias),
            ] {
                field.update(cx, |state, cx| state.set_value(value, window, cx));
            }
        });
        visual.run_until_parked();
        let stage = visual.debug_bounds("usage-price-stage").unwrap().center();
        visual.simulate_click(stage, Modifiers::default());
        visual.run_until_parked();
    }
    usage.read_with(visual, |view, _| {
        let page = view.prices.as_ref().unwrap();
        assert_eq!(page.error, None);
        assert!(page.form.is_none());
        assert!(page.batch.rows[&0].is_empty());
        assert_eq!(page.batch.drafts.len(), 2);
        let attempt = page.batch.attempts().next().unwrap();
        let changes = attempt.changes(&page.batch.rows[&0]).unwrap();
        assert!(changes[0].edit.price.is_some());
        assert_eq!(
            changes[1].edit,
            UsageModelPricing {
                price: None,
                alias: Some("codex/canonical".into())
            },
            "counting as another model stores only the other model"
        );
    });
    assert!(visual.debug_bounds("usage-price-save").is_some());
}

fn two_environments(
    visual: &mut VisualTestContext,
    usage: &Entity<UsageWindow>,
    rows: [UsageModelPricing; 2],
) {
    usage.update_in(visual, |view, _, cx| {
        let page = view.prices.as_mut().unwrap();
        page.targets.push(PriceTarget::Local);
        for (index, row) in rows.into_iter().enumerate() {
            page.batch
                .loaded(index, PriceRows::from([(FIXTURE.into(), row)]));
        }
        cx.notify();
    });
    visual.run_until_parked();
    for selector in ["usage-price-targets", "usage-price-target-1"] {
        let control = visual.debug_bounds(selector).unwrap().center();
        visual.simulate_click(control, Modifiers::default());
        visual.run_until_parked();
    }
    usage.update_in(visual, |view, window, cx| {
        assert_eq!(view.prices.as_ref().unwrap().batch.selected.len(), 2);
        view.edit_price_row(Some(FIXTURE.into()), window, cx);
    });
    visual.run_until_parked();
}

const FIXTURE: &str = "codex/fixture";

fn priced(input: f64, cache: f64) -> UsageModelPricing {
    use bruhs_models::agent_extensions::ModelPrice;
    UsageModelPricing {
        price: Some(ModelPrice {
            input_per_million: input,
            output_per_million: 4.,
            cache_read_per_million: cache,
            cache_write_per_million: 0.,
            fast: None,
        }),
        alias: None,
    }
}

#[gpui::test]
fn differing_rates_start_blank_list_each_environment_and_a_blank_never_writes(
    cx: &mut TestAppContext,
) {
    cx.update(bruhs_ui::init);
    let (usage, visual) = cx.add_window_view(with_empty_prices);
    visual.update(|window, _| window.activate_window());
    two_environments(visual, &usage, [priced(2., 0.5), priced(3., 1.)]);
    assert!(visual.debug_bounds("usage-price-differences").is_some());
    usage.update_in(visual, |view, window, cx| {
            let form = view.prices.as_ref().unwrap().form.as_ref().unwrap();
            assert_eq!(form.source, Some(PriceSource::Rates));
            assert_eq!(
                form.differences,
                [
                    "Input differs: This computer $2, This computer $3",
                    "Cache read differs: This computer $0.5, This computer $1",
                ]
            );
            assert_eq!(form.rates[0][0].read(cx).value().as_ref(), "");
            assert_eq!(form.rates[0][1].read(cx).value().as_ref(), "4");
            assert_eq!(form.rates[0][2].read(cx).value().as_ref(), "");
            form.rates[0][1].update(cx, |state, cx| state.set_value("9", window, cx));
            view.stage_price_row(window, cx);
            let page = view.prices.as_ref().unwrap();
            assert_eq!(page.error, None);
            let mut written = Vec::new();
            for attempt in page.batch.attempts() {
                let rows = attempt.rows.as_ref().unwrap();
                let changes = attempt.changes(rows).unwrap();
                let price = changes[0].edit.price.as_ref().unwrap();
                written.push([
                    price.input_per_million,
                    price.output_per_million,
                    price.cache_read_per_million,
                ]);
            }
            assert_eq!(
                written,
                [[2., 9., 0.5], [3., 9., 1.]],
                "each environment keeps its own input and cache rates; the cache rate never takes the input rate"
            );
        });
}

#[gpui::test]
fn a_conflict_in_pricing_method_forces_a_choice(cx: &mut TestAppContext) {
    cx.update(bruhs_ui::init);
    let (usage, visual) = cx.add_window_view(with_empty_prices);
    visual.update(|window, _| window.activate_window());
    let counted = UsageModelPricing {
        price: None,
        alias: Some("codex/other".into()),
    };
    two_environments(visual, &usage, [priced(2., 0.5), counted]);
    usage.update_in(visual, |view, window, cx| {
        assert_eq!(
            view.prices.as_ref().unwrap().form.as_ref().unwrap().source,
            None
        );
        view.stage_price_row(window, cx);
        let page = view.prices.as_ref().unwrap();
        assert_eq!(
            page.error.as_deref(),
            Some("These environments price codex/fixture differently. Choose how to price it.")
        );
        assert!(page.form.is_some() && page.batch.drafts.is_empty());
    });
    let none = visual
        .debug_bounds("usage-price-source-none")
        .expect("No price choice")
        .center();
    visual.simulate_click(none, Modifiers::default());
    visual.run_until_parked();
    usage.update_in(visual, |view, window, cx| {
        view.stage_price_row(window, cx);
        let page = view.prices.as_ref().unwrap();
        assert_eq!(page.error, None);
        for attempt in page.batch.attempts() {
            let changes = attempt.changes(attempt.rows.as_ref().unwrap()).unwrap();
            assert_eq!(changes[0].edit, UsageModelPricing::default());
        }
    });
}
