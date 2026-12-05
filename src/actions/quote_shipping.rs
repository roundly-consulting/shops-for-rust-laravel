use money_for_rust_laravel::Money;

use crate::address::Address;
use crate::error::ShopsError;
use crate::models::Order;

/// Quotes what shipping an order to a destination costs, through the bound
/// [`ShippingMethod`](crate::ShippingMethod).
#[derive(Clone, Copy, Debug, Default)]
pub struct QuoteShipping;

impl QuoteShipping {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The cost of shipping `order` to `destination`.
    ///
    /// # Errors
    ///
    /// The shipping method's error.
    pub async fn execute(&self, order: &Order, destination: &Address) -> Result<Money, ShopsError> {
        crate::services::shipping_method()
            .await?
            .quote(order, destination)
            .await
    }
}
