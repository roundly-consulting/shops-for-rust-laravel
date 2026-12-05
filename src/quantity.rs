//! Line quantities (the PHP `Quantity`): whole numbers of items from 1 to 32767 (the
//! `smallint` the line tables store).

use crate::error::ShopsError;

/// The smallest quantity.
pub const MIN: i64 = 1;
/// The largest quantity.
pub const MAX: i64 = 32_767;

/// `quantity` when it is a valid line quantity.
///
/// # Errors
///
/// [`ShopsError::InvalidQuantity`] below 1 or above [`MAX`].
pub fn assert_valid(quantity: i64) -> Result<i64, ShopsError> {
    if quantity < MIN {
        return Err(ShopsError::not_positive(quantity));
    }
    if quantity > MAX {
        return Err(ShopsError::InvalidQuantity(format!(
            "A quantity must be at most {MAX}, got {quantity}."
        )));
    }
    Ok(quantity)
}

/// A quantity as request input sends it: an integer string (`"3"`). Fractions, floats and
/// anything else are refused, never rounded.
///
/// # Errors
///
/// [`ShopsError::InvalidQuantity`] for a value that isn't a whole number, or one out of range.
pub fn normalize(value: &str) -> Result<i64, ShopsError> {
    let digits = value.strip_prefix('-').unwrap_or(value);
    if digits.is_empty() || digits.len() > 18 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        let shown: String = value.chars().take(31).collect();
        let shown = if value.chars().count() > 32 {
            format!("{shown}…")
        } else {
            value.to_owned()
        };
        return Err(ShopsError::InvalidQuantity(format!(
            "A quantity must be a whole number of items, got \"{shown}\"."
        )));
    }
    assert_valid(value.parse().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_checks_the_range_and_the_shape() {
        assert_eq!(assert_valid(1).unwrap(), 1);
        assert_eq!(
            assert_valid(0).unwrap_err().to_string(),
            "A quantity must be at least 1, got 0."
        );
        assert_eq!(
            assert_valid(40_000).unwrap_err().to_string(),
            "A quantity must be at most 32767, got 40000."
        );
        assert_eq!(normalize("3").unwrap(), 3);
        assert_eq!(
            normalize("-2").unwrap_err().to_string(),
            "A quantity must be at least 1, got -2."
        );
        assert_eq!(
            normalize("1.5").unwrap_err().to_string(),
            "A quantity must be a whole number of items, got \"1.5\"."
        );
        assert!(normalize(&"9".repeat(40)).unwrap_err().to_string().contains('…'));
    }
}
