use super::{Field, Form, Kind, LifeContext, Operation, Record};
use bruhs_models::{
    csv_import_notice, csv_transactions, finance_copy as copy, finance_entry, format_money,
    format_money_totals, EpochMs, FinanceField,
};
use std::sync::Arc;

#[cfg(test)]
mod tests;

const TRANSACTION_ROWS: usize = 8;

const fn field(words: FinanceField) -> Field {
    Field {
        label: words.label,
        placeholder: words.placeholder,
    }
}

pub(super) fn form(kind: Kind) -> Form {
    match kind {
        Kind::Account => Form {
            title: "Accounts",
            submit: copy::ADD_ACCOUNT,
            fields: const { &[field(copy::ACCOUNT_NAME), field(copy::ACCOUNT_BALANCE)] },
        },
        Kind::Spend => Form {
            title: "Transactions",
            submit: copy::ADD_SPEND,
            fields: const {
                &[
                    field(copy::MERCHANT),
                    field(copy::SPEND_AMOUNT),
                    field(copy::SPEND_CATEGORY),
                ]
            },
        },
        Kind::Budget => Form {
            title: "Budgets",
            submit: copy::ADD_BUDGET,
            fields: const { &[field(copy::BUDGET_CATEGORY), field(copy::BUDGET_LIMIT)] },
        },
        Kind::Income => Form {
            title: "Income",
            submit: copy::ADD_INCOME,
            fields: const { &[field(copy::INCOME_NAME), field(copy::INCOME_AMOUNT)] },
        },
        Kind::Holding => Form {
            title: "Holdings",
            submit: copy::ADD_HOLDING,
            fields: const { &[field(copy::HOLDING_SYMBOL), field(copy::HOLDING_VALUE)] },
        },
        Kind::Csv => Form {
            title: "CSV import",
            submit: "Import rows",
            fields: const {
                &[Field {
                    label: "Finance CSV rows",
                    placeholder: "Coffee, Food, -5.25, client meeting",
                }]
            },
        },
        _ => unreachable!("health form requested from finance"),
    }
}

pub(super) fn summary(data: &LifeContext) -> String {
    summary_at(data, EpochMs::now().as_millis())
}

fn summary_at(data: &LifeContext, now: i64) -> String {
    let ledger = &data.finance;
    format!(
        "Manual net worth {} · Spend, trailing 30 days {} · Expected monthly income {} · {}",
        format_money_totals(ledger.net_worth_totals()),
        format_money_totals(ledger.trailing_spend_totals(now, 30)),
        format_money_totals(ledger.monthly_income_totals()),
        ledger.budgets_and_income_summary()
    )
}

pub(super) fn records(data: &LifeContext, kind: Kind, _now: i64) -> Vec<Record> {
    let ledger = &data.finance;
    match kind {
        Kind::Account => ledger
            .accounts
            .iter()
            .map(|account| Record {
                title: account.name.clone(),
                detail: format!(
                    "{} · {}",
                    account.kind.label(),
                    format_money(i128::from(account.balance_minor), &account.currency)
                ),
                operation: Some(Operation::DeleteAccount(account.id.clone())),
            })
            .collect(),
        Kind::Spend => ledger
            .transactions
            .iter()
            .take(TRANSACTION_ROWS)
            .map(|transaction| Record {
                title: transaction.merchant.clone(),
                detail: format!(
                    "{} · {}",
                    transaction.category,
                    format_money(i128::from(transaction.amount_minor), &transaction.currency)
                ),
                operation: Some(Operation::DeleteTransaction(transaction.id.clone())),
            })
            .collect(),
        Kind::Budget => ledger
            .budgets
            .iter()
            .map(|budget| Record {
                title: budget.category.clone(),
                detail: format_money(i128::from(budget.monthly_limit_minor), &budget.currency),
                operation: None,
            })
            .collect(),
        Kind::Income => ledger
            .income_streams
            .iter()
            .map(|income| Record {
                title: income.name.clone(),
                detail: format_money(i128::from(income.expected_monthly_minor), &income.currency),
                operation: None,
            })
            .collect(),
        Kind::Holding => ledger
            .holdings
            .iter()
            .map(|holding| Record {
                title: holding.label(),
                detail: String::new(),
                operation: None,
            })
            .collect(),
        Kind::Csv => vec![Record {
            title: "Paste local rows as merchant, category, signed amount, optional note.".into(),
            detail: "Nothing is uploaded.".into(),
            operation: None,
        }],
        _ => Vec::new(),
    }
}

pub(super) fn add(
    data: &mut LifeContext,
    kind: Kind,
    values: &[String],
    now: i64,
) -> Result<String, String> {
    let value = |i: usize| values.get(i).map_or("", String::as_str);
    let ledger = &mut data.finance;
    let mut notice = String::new();
    match kind {
        Kind::Account => finance_entry::account(value(0), value(1), now)
            .map(|entry| ledger.accounts.insert(0, entry)),
        Kind::Spend => finance_entry::spend(value(0), value(1), value(2), now)
            .map(|entry| ledger.transactions.insert(0, entry.into())),
        Kind::Budget => {
            finance_entry::budget(value(0), value(1)).map(|entry| ledger.budgets.insert(0, entry))
        }
        Kind::Income => finance_entry::income(value(0), value(1))
            .map(|entry| ledger.income_streams.insert(0, entry)),
        Kind::Holding => finance_entry::holding(value(0), value(1), now)
            .map(|entry| ledger.holdings.insert(0, entry)),
        Kind::Csv => {
            let imported = csv_transactions(value(0), now);
            notice = csv_import_notice(imported.len());
            if imported.is_empty() {
                return Err(notice);
            }
            ledger
                .transactions
                .splice(0..0, imported.into_iter().map(Arc::new));
            Ok(())
        }
        _ => return Err("Choose a finance form.".into()),
    }
    .map_err(|error| error.to_string())?;
    ledger.updated_at_ms = now;
    Ok(notice)
}

fn remove<T>(rows: &mut Vec<T>, id: &str, key: impl Fn(&T) -> &str) -> Result<(), String> {
    let mut matches = rows.iter().enumerate().filter(|(_, row)| key(row) == id);
    let Some((index, _)) = matches.next() else {
        return Err("That record is no longer available.".into());
    };
    if id.trim().is_empty() || matches.next().is_some() {
        return Err("Could not identify one record to delete.".into());
    }
    rows.remove(index);
    Ok(())
}

pub(super) fn apply(data: &mut LifeContext, op: &Operation, now: i64) -> Result<(), String> {
    let ledger = &mut data.finance;
    match op {
        Operation::DeleteAccount(id) => remove(&mut ledger.accounts, id, |account| &account.id)?,
        Operation::DeleteTransaction(id) => {
            remove(&mut ledger.transactions, id, |transaction| &transaction.id)?
        }
        _ => return Err("Choose an account or transaction.".into()),
    }
    ledger.updated_at_ms = now;
    Ok(())
}
