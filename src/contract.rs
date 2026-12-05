use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::address::{Address, AddressBook};
use crate::current_shop::CurrentShopHandle;
use crate::data::PlaceOrderData;
use crate::discounts::DiscountResult;
use crate::enums::{Status, StockReason};
use crate::error::ShopsError;
use crate::models::{Cart, CartItem, Order, ProductVariant, StockAdjustment};
use crate::payments::PaymentResult;

/// Everything the package offers an application (the PHP `Shops` facade). The
/// [`ShopsManager`](crate::ShopsManager) implements it; a test swaps in
/// [`ShopsFake`](crate::ShopsFake).
///
/// The scoped areas are handles on `dyn ShopsApi`: `cart(..)` ([`CartHandle`](crate::CartHandle)),
/// `order(..)` ([`OrderHandle`](crate::OrderHandle)), `inventory(..)`
/// ([`InventoryHandle`](crate::InventoryHandle)), `coupons()` ([`CouponsHandle`](crate::CouponsHandle)),
/// `current()` ([`CurrentShopHandle`](crate::CurrentShopHandle)) and `addresses()`
/// ([`AddressBook`](crate::AddressBook)). Every state change a handle (or a model method such as
/// `cart.add(..)` / `order.mark_paid()`) makes goes through one of the operations below, so the
/// fake records it.
#[async_trait]
pub trait ShopsApi: Send + Sync {
    /// Adds `quantity` of `variant` to `cart`, snapshotting its price; a variant already in the
    /// cart increments its line.
    async fn add_to_cart(&self, cart: &Cart, variant: &ProductVariant, quantity: i64) -> Result<CartItem, ShopsError>;

    /// Sets a line's quantity; 0 removes it (none).
    async fn update_cart_item(
        &self,
        cart: &Cart,
        item: &CartItem,
        quantity: i64,
    ) -> Result<Option<CartItem>, ShopsError>;

    /// Removes a line.
    async fn remove_from_cart(&self, cart: &Cart, item: &CartItem) -> Result<(), ShopsError>;

    /// Removes every line; the cart stays.
    async fn clear_cart(&self, cart: &Cart) -> Result<Cart, ShopsError>;

    /// Checks the cart out.
    async fn place_order(&self, cart: &Cart, data: PlaceOrderData) -> Result<Order, ShopsError>;

    /// Moves an order to `to`.
    async fn transition(&self, order: &Order, to: Status) -> Result<Order, ShopsError>;

    /// Charges an order (store credit first, then the gateway).
    async fn charge(&self, order: &Order) -> Result<PaymentResult, ShopsError>;

    /// Moves a variant's stock by `delta` for `reason`.
    async fn adjust_stock(
        &self,
        variant: &ProductVariant,
        delta: i64,
        reason: StockReason,
        reference: Option<&ModelRef>,
        note: Option<&str>,
    ) -> Result<StockAdjustment, ShopsError>;

    /// What shipping `order` to `destination` costs.
    async fn quote_shipping(&self, order: &Order, destination: &Address) -> Result<Money, ShopsError>;

    /// Pays for `order` with its buyer's store credit (at most `amount`); the remainder to charge.
    async fn apply_store_credit(&self, order: &Order, amount: Option<&Money>) -> Result<Money, ShopsError>;

    /// Hands `order`'s applied store credit back; the amount returned.
    async fn restore_store_credit(&self, order: &Order) -> Result<Option<Money>, ShopsError>;

    /// What `code` would take off `goods`, through the bound
    /// [`DiscountResolver`](crate::DiscountResolver); records no redemption.
    async fn preview_coupon(&self, code: &str, goods: &Money) -> Result<DiscountResult, ShopsError> {
        crate::services::discount_resolver().await?.resolve(code, goods).await
    }
}

impl dyn ShopsApi {
    /// The shop the current request, job or scoped block belongs to.
    #[must_use]
    pub fn current(&self) -> CurrentShopHandle {
        CurrentShopHandle
    }

    /// A customer's saved addresses, mapped to order address snapshots.
    #[must_use]
    pub fn addresses(&self) -> AddressBook {
        AddressBook
    }
}
