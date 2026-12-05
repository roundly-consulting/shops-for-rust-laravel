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
/// store them. A numeric string key (`"05"`, as a form posts it) is read as the integer it spells,
/// as PHP compares it.
pub(crate) fn morph(
    model: &package_toolkit_for_rust_laravel::reference::ModelRef,
) -> Result<(String, i64), ShopsError> {
    use package_toolkit_for_rust_laravel::reference::RefKey;

    match &model.id {
        RefKey::Int(id) => Ok((model.kind.clone(), *id)),
        RefKey::String(text) => {
            let trimmed = text.trim();
            if !trimmed.is_empty()
                && trimmed.bytes().all(|byte| byte.is_ascii_digit())
                && let Ok(id) = trimmed.parse::<i64>()
            {
                return Ok((model.kind.clone(), id));
            }
            Err(ShopsError::UnsupportedKey(model.clone()))
        }
    }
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
