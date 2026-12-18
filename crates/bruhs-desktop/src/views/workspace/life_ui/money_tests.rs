use super::super::load_desktop_state_from_path;
use super::{theme, DesktopState, FinanceEntryKind, Workspace};
use gpui::AppContext;
use std::{cell::RefCell, fs, rc::Rc};

#[gpui::test]
async fn native_finance_forms_preserve_exact_amounts_and_invalid_drafts(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().unwrap());
    });
    let cell = Rc::new(RefCell::new(None));
    let capture = cell.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *capture.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = cell.borrow().clone().unwrap();
    let dir = std::env::temp_dir().join(format!(
        "bruhs-native-money-{}",
        bruhs_models::Uuid::new_v4()
    ));
    let path = dir.join("state.json");
    workspace.update_in(cx, |w, _, _| {
        w.persistence_test_path = Some(path.clone());
        w.life_context = bruhs_models::LifeContext::default();
    });
    for kind in [
        FinanceEntryKind::Account,
        FinanceEntryKind::Spend,
        FinanceEntryKind::Budget,
        FinanceEntryKind::Income,
        FinanceEntryKind::Holding,
    ] {
        workspace.update_in(cx, |w, window, cx| {
            // Each card's form: its name field, then its amount.
            let fields = w.life_finance.fields(kind);
            fields[0].update(cx, |input, cx| input.set_value("Exact", window, cx));
            fields[1].update(cx, |input, cx| {
                input.set_value("90071992547409.93", window, cx)
            });
            w.add_finance_entry(kind, window, cx);
            assert!(w.life_notice.is_none());
            assert!(
                fields[1].read(cx).value().is_empty(),
                "an added entry clears"
            );
        });
        cx.condition(&workspace, |w, _| w.save_status.is_saved())
            .await;
    }
    let finance = load_desktop_state_from_path(&path)
        .unwrap()
        .unwrap()
        .life_context
        .finance;
    assert_eq!(finance.accounts[0].balance_minor, 9_007_199_254_740_993);
    assert_eq!(finance.transactions[0].amount_minor, -9_007_199_254_740_993);
    assert_eq!(
        finance.budgets[0].monthly_limit_minor,
        9_007_199_254_740_993
    );
    assert_eq!(
        finance.income_streams[0].expected_monthly_minor,
        9_007_199_254_740_993
    );
    assert_eq!(
        finance.holdings[0].current_value_minor,
        9_007_199_254_740_993
    );
    let before = fs::read(&path).unwrap();
    workspace.update_in(cx, |w, window, cx| {
        w.life_finance
            .account_name
            .update(cx, |input, cx| input.set_value("Retain", window, cx));
        w.life_finance
            .account_balance
            .update(cx, |input, cx| input.set_value("1e30", window, cx));
        w.persistence_error = Some("Existing disk failure".into());
        w.add_finance_entry(FinanceEntryKind::Account, window, cx);
        assert_eq!(
            w.life_notice.as_deref(),
            Some(bruhs_models::MoneyError::InvalidAmount.to_string().as_str())
        );
        assert_eq!(
            w.persistence_error.as_deref(),
            Some("Existing disk failure")
        );
        assert_eq!(
            w.life_finance.account_balance.read(cx).value().as_str(),
            "1e30"
        );
        assert_eq!(
            w.life_finance.account_name.read(cx).value().as_str(),
            "Retain"
        );
        assert_eq!(w.life_context.finance.accounts.len(), 1);
    });
    cx.run_until_parked();
    assert_eq!(fs::read(&path).unwrap(), before);
    fs::remove_dir_all(dir).unwrap();
}
