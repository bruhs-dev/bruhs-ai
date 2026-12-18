use super::*;

/// The amount is checked before the name, as the form always did, and
/// each message is the one the notice shows.
#[test]
fn finance_entries_check_the_amount_then_the_name() {
    assert_eq!(
        account("", "x", 0).unwrap_err(),
        FinanceEntryError::InvalidAmount
    );
    assert_eq!(
        account(" ", "10", 0).unwrap_err().to_string(),
        "Name the account first."
    );
    let checking = account("Checking", "2,500.00", 7).unwrap();
    assert_eq!(
        (checking.name.as_str(), checking.balance_minor),
        ("Checking", 250_000)
    );
    assert_eq!(
        budget("", "500").unwrap_err().to_string(),
        "Name the finance record first."
    );
    assert_eq!(budget("Food", "500").unwrap().monthly_limit_minor, 50_000);
    assert_eq!(
        income("Salary", "5000").unwrap().expected_monthly_minor,
        500_000
    );
    assert_eq!(
        holding("VTI", "12.5", 0).unwrap().current_value_minor,
        1_250
    );
    assert_eq!(
        FinanceEntryError::InvalidAmount.to_string(),
        MoneyError::InvalidAmount.to_string()
    );
}

#[test]
fn a_spend_is_negative_and_defaults_its_category() {
    let coffee = spend("Coffee", "4.50", " ", 0).unwrap();
    assert_eq!(coffee.amount_minor, -450);
    assert_eq!(coffee.category, "Other");
    let refund = spend("Shop", "-3", "Home", 0).unwrap();
    assert_eq!(refund.amount_minor, -300);
    assert_eq!(refund.category, "Home");
    assert_eq!(
        spend("", "1", "", 0).unwrap_err().to_string(),
        "Name the transaction first."
    );
}
