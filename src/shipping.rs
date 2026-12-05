//! Shipping: the method contract and the bundled free shipping.

use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::async_trait;

use crate::address::Address;
use crate::error::ShopsError;
use crate::models::Order;

/// Quotes what shipping an order costs. Checkout quotes the shipping address through it (unless
/// the caller chose a cost) and snapshots the result. Bind your carrier's as
/// `Arc<dyn ShippingMethod>` in `with_services`.
#[async_trait]
pub trait ShippingMethod: Send + Sync {
    /// The cost of shipping `order` to `destination`, in the order's currency.
    async fn quote(&self, order: &Order, destination: &Address) -> Result<Money, ShopsError>;

    /// The method's name.
    fn label(&self) -> String;
}

/// Free shipping (the default binding).
#[derive(Clone, Copy, Debug, Default)]
pub struct FreeShippingMethod;

#[async_trait]
impl ShippingMethod for FreeShippingMethod {
    async fn quote(&self, order: &Order, _destination: &Address) -> Result<Money, ShopsError> {
        Ok(Money::zero(order.money_currency()?)?)
    }

    fn label(&self) -> String {
        "Free shipping".to_owned()
    }
}
