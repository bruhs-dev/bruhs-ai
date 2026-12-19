use super::*;

#[test]
fn csv_import_is_bounded_and_skips_headers() {
    let rows = csv_transactions(
        "merchant,category,amount,note\nCoffee,Food,-4.50,Meeting\nBad,row,nope",
        10,
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].amount_minor, -450);
    assert_eq!(rows[0].note.as_deref(), Some("Meeting"));
    assert_eq!(rows[0].occurred_at_ms, 10);
    let many = "a,b,1\n".repeat(2_500);
    assert_eq!(csv_transactions(&many, 0).len(), CSV_IMPORT_ROW_LIMIT);
}

#[test]
fn csv_rows_keep_their_order_sign_and_trimmed_fields() {
    let rows = csv_transactions(" Shop , Home , $1,234.56\nRefund, Food, +3\nShort,1", 0);
    // A comma inside an amount splits the field, so the first row is
    // read as amount "$1" with "234.56" as its note.
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (rows[0].merchant.as_str(), rows[0].category.as_str()),
        ("Shop", "Home")
    );
    assert_eq!(rows[0].amount_minor, 100);
    assert_eq!(rows[0].note.as_deref(), Some("234.56"));
    assert_eq!(rows[1].amount_minor, 300);
    assert_eq!(rows[1].note, None);
}

#[test]
fn the_notice_counts_what_was_imported() {
    assert_eq!(csv_import_notice(0), "No valid CSV rows found.");
    assert_eq!(csv_import_notice(1), "Imported 1 transaction locally.");
    assert_eq!(csv_import_notice(3), "Imported 3 transactions locally.");
}
