use super::*;
use bruhs_models::{
    FinanceAccount, FinanceTransaction, Holding, IncomeStream, MoneyError, CSV_IMPORT_ROW_LIMIT,
};

const FORMS: [Kind; 5] = [
    Kind::Account,
    Kind::Spend,
    Kind::Budget,
    Kind::Income,
    Kind::Holding,
];

#[test]
fn finance_forms_share_accessible_labels_placeholders_and_field_order() {
    let rows = [
        (
            Kind::Account,
            "Accounts",
            copy::ADD_ACCOUNT,
            vec![copy::ACCOUNT_NAME, copy::ACCOUNT_BALANCE],
        ),
        (
            Kind::Spend,
            "Transactions",
            copy::ADD_SPEND,
            vec![copy::MERCHANT, copy::SPEND_AMOUNT, copy::SPEND_CATEGORY],
        ),
        (
            Kind::Budget,
            "Budgets",
            copy::ADD_BUDGET,
            vec![copy::BUDGET_CATEGORY, copy::BUDGET_LIMIT],
        ),
        (
            Kind::Income,
            "Income",
            copy::ADD_INCOME,
            vec![copy::INCOME_NAME, copy::INCOME_AMOUNT],
        ),
        (
            Kind::Holding,
            "Holdings",
            copy::ADD_HOLDING,
            vec![copy::HOLDING_SYMBOL, copy::HOLDING_VALUE],
        ),
    ];
    for (kind, title, submit, words) in rows {
        let form = form(kind);
        assert_eq!(form.title, title);
        assert_eq!(form.submit, submit);
        assert_eq!(form.fields.len(), words.len());
        for (actual, expected) in form.fields.iter().zip(words) {
            assert_eq!(actual.label, expected.label);
            assert_eq!(actual.placeholder, expected.placeholder);
        }
    }
    let csv = form(Kind::Csv);
    assert_eq!(csv.submit, "Import rows");
    assert_eq!(csv.fields[0].label, "Finance CSV rows");
}

#[test]
fn finance_amounts_above_the_exact_float_range_keep_every_cent_and_timestamp() {
    let mut data = LifeContext::default();
    let values = [" Exact ".into(), "90071992547409.93".into()];
    for kind in FORMS {
        assert_eq!(add(&mut data, kind, &values, 42).unwrap(), "");
        let rows = records(&data, kind, 42);
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(
            row.operation.is_some(),
            matches!(kind, Kind::Account | Kind::Spend)
        );
        assert!(
            row.title.contains("$90071992547409.93 USD")
                || row.detail.contains("$90071992547409.93 USD")
        );
    }
    let ledger = &data.finance;
    assert_eq!(ledger.updated_at_ms, 42);
    assert_eq!(ledger.accounts[0].updated_at_ms, 42);
    assert_eq!(ledger.transactions[0].occurred_at_ms, 42);
    assert_eq!(ledger.holdings[0].updated_at_ms, 42);
    assert_eq!(ledger.accounts[0].balance_minor, 9_007_199_254_740_993);
    assert_eq!(ledger.transactions[0].amount_minor, -9_007_199_254_740_993);
    assert_eq!(ledger.budgets[0].monthly_limit_minor, 9_007_199_254_740_993);
    assert_eq!(
        ledger.income_streams[0].expected_monthly_minor,
        9_007_199_254_740_993
    );
    assert_eq!(
        ledger.holdings[0].current_value_minor,
        9_007_199_254_740_993
    );
    assert_eq!(ledger.holdings[0].symbol, "EXACT");
    assert_eq!(
        records(&data, Kind::Spend, 42)[0].detail,
        "Other: −$90071992547409.93 USD"
    );
    assert_eq!(records(&data, Kind::Account, 42)[0].title, "Exact");
    assert_eq!(
        records(&data, Kind::Account, 42)[0].detail,
        "Checking: $90071992547409.93 USD"
    );
}

#[test]
fn invalid_finance_entries_leave_all_records_and_timestamps_untouched() {
    let mut data = LifeContext::default();
    add(
        &mut data,
        Kind::Spend,
        &["Earlier".into(), "1.23".into()],
        100,
    )
    .unwrap();
    let before = data.clone();
    for kind in FORMS {
        for input in ["1e30", "1.234", "92233720368547758.08", ""] {
            let result = add(&mut data, kind, &["".into(), input.into()], 101);
            assert_eq!(result.unwrap_err(), MoneyError::InvalidAmount.to_string());
        }
        assert!(add(&mut data, kind, &[" ".into(), "1".into()], 101).is_err());
    }
    assert_eq!(
        add(
            &mut data,
            Kind::Csv,
            &["merchant,category,amount\nbad,row,1e30".into()],
            102
        ),
        Err(csv_import_notice(0))
    );
    assert_eq!(data, before);
}

#[test]
fn csv_import_preserves_sign_and_order_and_only_projects_eight_recent_rows() {
    let mut data = LifeContext::default();
    let text =
        "merchant,category,amount,note\nCafe,Food,-5.25, Lunch \nBad,x,bad\nRefund,Other,+2.10";
    assert_eq!(
        add(&mut data, Kind::Csv, &[text.into()], 17).unwrap(),
        csv_import_notice(2)
    );
    let ledger = &data.finance;
    assert_eq!(ledger.updated_at_ms, 17);
    assert_eq!(ledger.transactions[0].merchant, "Cafe");
    assert_eq!(ledger.transactions[0].note.as_deref(), Some("Lunch"));
    assert_eq!(ledger.transactions[0].amount_minor, -525);
    assert_eq!(ledger.transactions[1].amount_minor, 210);
    let rows = "Sample,Category,-1.50\n".repeat(CSV_IMPORT_ROW_LIMIT + 1);
    assert_eq!(
        add(&mut data, Kind::Csv, &[rows], 19).unwrap(),
        csv_import_notice(CSV_IMPORT_ROW_LIMIT)
    );
    assert_eq!(data.finance.transactions.len(), CSV_IMPORT_ROW_LIMIT + 2);
    assert_eq!(data.finance.transactions[0].occurred_at_ms, 19);
    assert_eq!(
        data.finance.transactions[CSV_IMPORT_ROW_LIMIT].merchant,
        "Cafe"
    );
    let listed = records(&data, Kind::Spend, 19);
    assert_eq!(listed.len(), 8);
    assert_eq!(listed[0].detail, "Category: −$1.50 USD");
    let imported = records(&data, Kind::Csv, 19);
    assert_eq!(imported.len(), listed.len());
    for (row, original) in imported.iter().zip(listed) {
        assert_eq!(row.title, original.title);
        assert_eq!(row.detail, original.detail);
        assert_eq!(row.operation, original.operation);
    }
}

#[test]
fn finance_summary_respects_currency_boundaries_time_window_and_linked_holdings() {
    let mut data = LifeContext::default();
    let now = 30 * 86_400_000i64;
    let ledger = &mut data.finance;
    let mut account = FinanceAccount::manual("Local", 123, now);
    account.currency = "JPY".into();
    let mut linked = Holding::manual("Included", 120, now);
    linked.account_id = Some(account.id.clone());
    ledger.accounts.push(account);
    ledger
        .holdings
        .extend([linked, Holding::manual("Other", 25, now)]);
    for (delta, at) in [(-2, 0), (-3, now), (-10, -1), (-20, now + 1), (30, now)] {
        ledger
            .transactions
            .push(FinanceTransaction::manual("Test", "Food", delta, at).into());
    }
    let mut inactive = IncomeStream::monthly("Past", 800);
    inactive.active = false;
    ledger
        .income_streams
        .extend([inactive, IncomeStream::monthly("New", 700)]);
    assert_eq!(summary_at(&data,now).line, "Manual net worth JPY 123 minor units, $0.25 USD; spend, trailing 30 days $0.05 USD; expected monthly income $7.00 USD; 0 budgets, 2 income streams");
}

#[test]
fn delete_by_identity_preserves_newer_entries_and_rejects_stale_or_ambiguous_rows() {
    for kind in [Kind::Account, Kind::Spend] {
        let mut data = LifeContext::default();
        add(&mut data, kind, &["first".into(), "1".into()], 5).unwrap();
        let op = records(&data, kind, 5).remove(0).operation.unwrap();
        add(&mut data, kind, &["second".into(), "2".into()], 7).unwrap();
        apply(&mut data, &op, 8).unwrap();
        let rows = records(&data, kind, 8);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "second");
        assert_eq!(data.finance.updated_at_ms, 8);
        assert!(apply(&mut data, &op, 9).is_err());
        assert_eq!(data.finance.updated_at_ms, 8);
        if kind == Kind::Account {
            data.finance.accounts.push(data.finance.accounts[0].clone());
        } else {
            data.finance
                .transactions
                .push(data.finance.transactions[0].clone());
        }
        let original = data.clone();
        assert!(apply(&mut data, rows[0].operation.as_ref().unwrap(), 10).is_err());
        assert_eq!(data, original);
    }
}
