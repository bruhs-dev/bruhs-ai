use super::*;

#[test]
fn net_worth_avoids_double_counting_linked_holdings() {
    let mut ledger = FinanceLedger::default();
    let account = FinanceAccount::manual("Brokerage", 10_000, 1);
    let account_id = account.id.clone();
    ledger.accounts.push(account);
    let mut linked = Holding::manual("BRUH", 8_000, 1);
    linked.account_id = Some(account_id);
    ledger.holdings.push(linked);
    ledger.holdings.push(Holding::manual("OTHER", 2_000, 1));
    assert_eq!(
        ledger.net_worth_totals().unwrap().minor("USD"),
        Some(12_000)
    );
}

#[test]
fn habit_toggle_is_reversible_and_day_scoped() {
    let mut habit = Habit::weekly("Walk", 5);
    habit.toggle_day(DAY_MS + 10);
    habit.toggle_day(DAY_MS + 20);
    assert!(habit.completion_days.is_empty());
}

#[test]
fn budget_insight_names_evidence_and_disclaimer() {
    let mut context = LifeContext::default();
    let budget = FinanceBudget::monthly("Food", 10_000);
    context.finance.budgets.push(budget);
    context
        .finance
        .transactions
        .push(FinanceTransaction::manual("Market", "Food", -9_000, 100).into());
    let insights = context.insights(&[], 100);
    assert_eq!(insights.len(), 1);
    assert!(insights[0].evidence.contains("9000"));
    assert!(insights[0].disclaimer.contains("not financial advice"));
}

#[test]
fn agent_prompt_requires_opt_in_and_redacts_amounts_by_default() {
    let mut context = LifeContext::default();
    context
        .finance
        .accounts
        .push(FinanceAccount::manual("Cash", 123_456, 1));
    assert!(life_agent_prompt(&context, &[], 1).is_err());
    context.finance.privacy.allow_agent_context = true;
    let prompt = life_agent_prompt(&context, &[], 1).expect("enabled context");
    assert!(prompt.contains("[amount redacted]"));
    assert!(!prompt.contains("123456"));
    assert!(prompt.contains("untrusted reference data"));
    assert!(prompt.len() < 8_000);
}
