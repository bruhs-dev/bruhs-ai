//! The Life page's short record summaries, so both apps say the same thing.

use super::{FinanceLedger, HealthJournal, Holding};
use crate::models::format_money;

/// `count` and the noun for it: "1 budget", "2 budgets".
fn counted(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

impl FinanceLedger {
    /// The Budgets & income card: "2 budgets, 1 income stream".
    pub fn budgets_and_income_summary(&self) -> String {
        format!(
            "{}, {}",
            counted(self.budgets.len(), "budget", "budgets"),
            counted(self.income_streams.len(), "income stream", "income streams")
        )
    }
}

impl HealthJournal {
    /// The Sleep & recovery card: "3 sleep logs, 1 recovery log".
    pub fn sleep_and_recovery_summary(&self) -> String {
        format!(
            "{}, {}",
            counted(self.sleep.len(), "sleep log", "sleep logs"),
            counted(self.recovery.len(), "recovery log", "recovery logs")
        )
    }
}

impl Holding {
    /// A holding's chip: its symbol and current value, "VTI, $12.50 USD".
    pub fn label(&self) -> String {
        format!(
            "{}, {}",
            self.symbol,
            format_money(i128::from(self.current_value_minor), &self.currency)
        )
    }
}

#[cfg(test)]
mod tests;
