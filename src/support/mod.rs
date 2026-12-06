//! Internal helpers.

pub(crate) mod slugs;

use laravel::numeric::Decimal;
use money_for_rust_laravel::{InvalidMoneyValue, Money, MoneyColumns, MoneyError};

use crate::error::ShopsError;

/// A non-null money column as money (`read` answers none only for a null amount).
pub(crate) fn money(key: &str, amount: &Decimal, currency: &str) -> Result<Money, ShopsError> {
    match MoneyColumns::read(key, Some(amount), Some(currency))? {
        Some(money) => Ok(money),
        None => Err(MoneyError::from(InvalidMoneyValue::Corrupt {
            key: key.to_owned(),
            reason: "the amount is missing".to_owned(),
        })
        .into()),
    }
}

/// A host model's morph name and integer key, as the open `{type}_type` / `{type}_id` columns
/// store them. A string key must spell the integer canonically (`"5"`): `"05"`, `" 5"` or `"+5"`
/// would alias key 5, so they are refused (`ModelRef::int_key`).
pub(crate) fn morph(
    model: &package_toolkit_for_rust_laravel::reference::ModelRef,
) -> Result<(String, i64), ShopsError> {
    model
        .int_key()
        .map(|id| (model.kind.clone(), id))
        .ok_or_else(|| ShopsError::UnsupportedKey(model.clone()))
}

/// The money library's currency-mismatch error between `expected` and `given` (the PHP
/// `CurrencyMismatch::between`), unless they are the same currency.
pub(crate) fn same_currency(
    expected: &money_for_rust_laravel::Currency,
    given: &money_for_rust_laravel::Currency,
) -> Result<(), ShopsError> {
    use money_for_rust_laravel::{CurrencyMismatch, MoneyError};

    if expected == given {
        return Ok(());
    }
    Err(MoneyError::CurrencyMismatch(CurrencyMismatch::Between {
        code: expected.code().to_owned(),
        exponent: expected.exponent(),
        other_code: given.code().to_owned(),
        other_exponent: given.exponent(),
    })
    .into())
}
