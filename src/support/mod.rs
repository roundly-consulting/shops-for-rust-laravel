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

/// A host model's morph name and key ([`HostKey`](crate::HostKey)), as the `customer` / `owner`
/// columns store them. Only the key's canonical spelling counts (`"5"`, a lowercase UUID, an
/// uppercase ULID): `"05"`, `" 5"` or `"+5"` would alias key 5, so they are refused.
pub(crate) fn morph(
    model: &package_toolkit_for_rust_laravel::reference::ModelRef,
) -> Result<(String, crate::HostKey), ShopsError> {
    crate::keys::parse(&model.id)
        .map(|id| (model.kind.clone(), id))
        .ok_or_else(|| ShopsError::UnsupportedKey(model.clone()))
}

/// A stock reference's morph name and key ([`ReferenceKey`](crate::ReferenceKey)): a host model
/// or the shop's own order, canonical spellings only.
pub(crate) fn reference(
    model: &package_toolkit_for_rust_laravel::reference::ModelRef,
) -> Result<(String, crate::ReferenceKey), ShopsError> {
    crate::keys::reference(&model.id)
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
