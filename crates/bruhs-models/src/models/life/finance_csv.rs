//! Pasted finance CSV rows, moved from the web Life page's `entries.rs` so
//! both apps import the same rows and say the same thing about them.

use super::FinanceTransaction;
use crate::models::parse_amount_minor;

/// The most rows one paste imports.
pub const CSV_IMPORT_ROW_LIMIT: usize = 2_000;

/// Pasted CSV rows `merchant, category, signed amount[, note]`, at most
/// [`CSV_IMPORT_ROW_LIMIT`]; a header row and rows without a valid amount
/// are skipped. Each becomes a manual transaction stamped `now_ms`.
pub fn csv_transactions(value: &str, now_ms: i64) -> Vec<FinanceTransaction> {
    value
        .lines()
        .take(CSV_IMPORT_ROW_LIMIT)
        .filter_map(|line| {
            let fields = line.split(',').map(str::trim).collect::<Vec<_>>();
            if fields.len() < 3 || fields[0].eq_ignore_ascii_case("merchant") {
                return None;
            }
            let amount = parse_amount_minor(fields[2]).ok()?;
            let mut transaction = FinanceTransaction::manual(
                fields[0],
                fields.get(1).copied().unwrap_or("Other"),
                amount,
                now_ms,
            );
            transaction.note = fields.get(3).map(|note| (*note).to_string());
            Some(transaction)
        })
        .collect()
}

/// What the Life page says after importing `count` rows.
pub fn csv_import_notice(count: usize) -> String {
    match count {
        0 => "No valid CSV rows found.".to_string(),
        1 => "Imported 1 transaction locally.".to_string(),
        count => format!("Imported {count} transactions locally."),
    }
}

#[cfg(test)]
mod tests;
