//! Input structs (the PHP DTOs).

use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::address::{Address, AddressBook};
use crate::error::ShopsError;

/// What checkout needs besides the cart (the PHP `PlaceOrderData`). `shipping_cost` is the
/// shipping the customer chose (in the cart's currency); leave it unset to have the bound
/// [`ShippingMethod`](crate::ShippingMethod) quote the `shipping` address. With neither, the
/// order carries no shipping charge.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaceOrderData {
    /// Where the invoice goes.
    pub billing: Option<Address>,
    /// Where the goods go.
    pub shipping: Option<Address>,
    /// A coupon code (default: the cart's own).
    pub coupon_code: Option<String>,
    /// A note.
    pub note: Option<String>,
    /// The buyer (default: the cart's owner).
    pub customer: Option<ModelRef>,
    /// The shipping the customer chose.
    pub shipping_cost: Option<Money>,
}

impl PlaceOrderData {
    /// No addresses, coupon, note, customer or shipping cost.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Billed to `address`.
    #[must_use]
    pub fn billing(mut self, address: Address) -> Self {
        self.billing = Some(address);
        self
    }

    /// Shipped to `address`.
    #[must_use]
    pub fn shipping(mut self, address: Address) -> Self {
        self.shipping = Some(address);
        self
    }

    /// With the coupon `code`.
    #[must_use]
    pub fn coupon_code(mut self, code: impl Into<String>) -> Self {
        self.coupon_code = Some(code.into());
        self
    }

    /// With `note`.
    #[must_use]
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// Bought by `customer`.
    #[must_use]
    pub fn customer(mut self, customer: ModelRef) -> Self {
        self.customer = Some(customer);
        self
    }

    /// With the shipping the customer chose.
    #[must_use]
    pub fn shipping_cost(mut self, cost: Money) -> Self {
        self.shipping_cost = Some(cost);
        self
    }

    /// The order data from `customer`'s saved addresses: its primary shipping and billing
    /// addresses (with the billing-same-as-shipping rule, default `SHOPS_BILLING_SAME_AS_SHIPPING`),
    /// and the customer linked to the order.
    ///
    /// # Errors
    ///
    /// The addresses package's error.
    pub async fn from_address_book(
        customer: ModelRef,
        billing_same_as_shipping: Option<bool>,
    ) -> Result<Self, ShopsError> {
        let defaults = AddressBook.defaults(&customer, billing_same_as_shipping).await?;
        Ok(Self {
            billing: defaults.billing,
            shipping: defaults.shipping,
            customer: Some(customer),
            ..Self::default()
        })
    }
}
