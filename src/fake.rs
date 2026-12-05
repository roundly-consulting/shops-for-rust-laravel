use std::sync::Mutex;

use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::address::Address;
use crate::contract::ShopsApi;
use crate::data::PlaceOrderData;
use crate::enums::{Status, StockReason};
use crate::error::ShopsError;
use crate::manager::ShopsManager;
use crate::models::{Cart, CartItem, Order, ProductVariant, StockAdjustment};
use crate::payments::PaymentResult;

/// What a recorded cart change did (the PHP `CartChange`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CartChange {
    /// A line was added (or merged).
    Added,
    /// A line's quantity was set.
    Updated,
    /// A line was removed (also an update to 0).
    Removed,
    /// Every line was removed.
    Cleared,
}

impl CartChange {
    /// The PHP value: `added`, `updated`, `removed`, `cleared`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Updated => "updated",
            Self::Removed => "removed",
            Self::Cleared => "cleared",
        }
    }
}

/// A checkout the fake recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedOrder {
    /// The cart.
    pub cart: Cart,
    /// The checkout data.
    pub data: PlaceOrderData,
    /// The placed order.
    pub order: Order,
}

/// A charge the fake recorded (failed ones too).
#[derive(Clone, Debug, PartialEq)]
pub struct ChargedOrder {
    /// The order.
    pub order: Order,
    /// How it went.
    pub result: PaymentResult,
}

/// A stock adjustment the fake recorded.
#[derive(Clone, Debug)]
pub struct AdjustedStock {
    /// The variant.
    pub variant: ProductVariant,
    /// The delta.
    pub delta: i64,
    /// The reason.
    pub reason: StockReason,
    /// The reference.
    pub reference: Option<ModelRef>,
}

#[derive(Debug, Default)]
struct Recorded {
    placed: Vec<PlacedOrder>,
    charged: Vec<ChargedOrder>,
    transitioned: Vec<(Order, Status)>,
    adjusted: Vec<AdjustedStock>,
    cart_changes: Vec<(Cart, CartChange)>,
}

/// The recording stand-in for the package's API (the PHP `Shops::fake()`), a spy: every
/// operation still runs (carts, orders and stock rows are real, events fire, a charge goes
/// through the bound gateway) and every state change is recorded, whether it came through
/// `shops()`, a handle or a model method (`cart.add(..)`, `order.mark_paid()`), which all go
/// through the API.
///
/// Only calls a host makes are recorded: the stock checkout reserves shows up as the placed
/// order, and the transitions a successful charge makes show up as the charge.
///
/// ```ignore
/// let fake = Arc::new(ShopsFake::default());
/// app.swap_as(fake.clone() as Arc<dyn ShopsApi>);
/// // … run the code under test …
/// fake.assert_order_placed(Some(&cart));
/// ```
#[derive(Debug, Default)]
pub struct ShopsFake {
    manager: ShopsManager,
    recorded: Mutex<Recorded>,
}

impl ShopsFake {
    fn with<T>(&self, read: impl FnOnce(&mut Recorded) -> T) -> T {
        let mut recorded = self.recorded.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        read(&mut recorded)
    }

    /// Every recorded checkout.
    #[must_use]
    pub fn placed(&self) -> Vec<PlacedOrder> {
        self.with(|recorded| recorded.placed.clone())
    }

    /// Every recorded charge.
    #[must_use]
    pub fn charged(&self) -> Vec<ChargedOrder> {
        self.with(|recorded| recorded.charged.clone())
    }

    /// Every recorded stock adjustment.
    #[must_use]
    pub fn adjusted(&self) -> Vec<AdjustedStock> {
        self.with(|recorded| recorded.adjusted.clone())
    }

    /// Asserts an order was placed: any, or one checked out from `cart`.
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_order_placed(&self, cart: Option<&Cart>) {
        let found = self.with(|recorded| {
            recorded
                .placed
                .iter()
                .any(|placed| cart.is_none_or(|cart| placed.cart.id == cart.id))
        });
        match cart {
            None => assert!(found, "Expected an order to be placed, but none was."),
            Some(cart) => assert!(
                found,
                "Expected an order to be placed from cart [{}], but none was.",
                cart.id
            ),
        }
    }

    /// Asserts no order was placed.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_placed(&self) {
        let count = self.with(|recorded| recorded.placed.len());
        assert!(count == 0, "Expected no order to be placed, but {count} were.");
    }

    /// Asserts an order was charged: any, or `order`. Failed charges count too.
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_charged(&self, order: Option<&Order>) {
        let found = self.with(|recorded| {
            recorded
                .charged
                .iter()
                .any(|charged| order.is_none_or(|order| charged.order.id == order.id))
        });
        match order {
            None => assert!(found, "Expected an order to be charged, but none was."),
            Some(order) => assert!(
                found,
                "Expected order [{}] to be charged, but it was not.",
                order.number
            ),
        }
    }

    /// Asserts no order was charged.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_charged(&self) {
        let count = self.with(|recorded| recorded.charged.len());
        assert!(
            count == 0,
            "Expected no order to be charged, but {count} charge(s) were made."
        );
    }

    /// Asserts an order was moved: any, or `order`, optionally only to `to`.
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_transitioned(&self, order: Option<&Order>, to: Option<Status>) {
        let found = self.with(|recorded| {
            recorded.transitioned.iter().any(|(moved, status)| {
                order.is_none_or(|order| moved.id == order.id) && to.is_none_or(|to| *status == to)
            })
        });
        let subject = order.map_or_else(|| "an order".to_owned(), |order| format!("order [{}]", order.number));
        let target = to.map_or_else(String::new, |to| format!(" to {to}"));
        assert!(found, "Expected {subject} to be transitioned{target}, but it was not.");
    }

    /// Asserts no order was moved.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_transitioned(&self) {
        let count = self.with(|recorded| recorded.transitioned.len());
        assert!(
            count == 0,
            "Expected no order to be transitioned, but {count} transition(s) were made."
        );
    }

    /// Asserts a variant's stock was adjusted: any, or `variant`, optionally by exactly `delta`
    /// and for `reason`.
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_stock_adjusted(
        &self,
        variant: Option<&ProductVariant>,
        delta: Option<i64>,
        reason: Option<StockReason>,
    ) {
        let found = self.with(|recorded| {
            recorded.adjusted.iter().any(|adjusted| {
                variant.is_none_or(|variant| adjusted.variant.id == variant.id)
                    && delta.is_none_or(|delta| adjusted.delta == delta)
                    && reason.is_none_or(|reason| adjusted.reason == reason)
            })
        });
        let subject = variant.map_or_else(
            || "a variant".to_owned(),
            |variant| format!("variant [{}]", variant.sku),
        );
        let by = delta.map_or_else(String::new, |delta| format!(" by {delta}"));
        let why = reason.map_or_else(String::new, |reason| format!(" ({reason})"));
        assert!(
            found,
            "Expected the stock of {subject} to be adjusted{by}{why}, but it was not."
        );
    }

    /// Asserts no stock was adjusted.
    ///
    /// # Panics
    ///
    /// When some was.
    #[track_caller]
    pub fn assert_nothing_stock_adjusted(&self) {
        let count = self.with(|recorded| recorded.adjusted.len());
        assert!(count == 0, "Expected no stock adjustment, but {count} were made.");
    }

    /// Asserts a cart was changed: any, or `cart`, optionally only by `change`.
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_cart_changed(&self, cart: Option<&Cart>, change: Option<CartChange>) {
        let found = self.with(|recorded| {
            recorded.cart_changes.iter().any(|(changed, kind)| {
                cart.is_none_or(|cart| changed.id == cart.id) && change.is_none_or(|change| *kind == change)
            })
        });
        let subject = cart.map_or_else(|| "a cart".to_owned(), |cart| format!("cart [{}]", cart.id));
        let how = change.map_or_else(String::new, |change| format!(" ({})", change.as_str()));
        assert!(found, "Expected {subject} to be changed{how}, but it was not.");
    }

    /// Asserts no cart was changed.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_cart_changed(&self) {
        let count = self.with(|recorded| recorded.cart_changes.len());
        assert!(count == 0, "Expected no cart change, but {count} were made.");
    }

    fn cart_changed(&self, cart: &Cart, change: CartChange) {
        self.with(|recorded| recorded.cart_changes.push((cart.clone(), change)));
    }
}

#[async_trait]
impl ShopsApi for ShopsFake {
    async fn add_to_cart(&self, cart: &Cart, variant: &ProductVariant, quantity: i64) -> Result<CartItem, ShopsError> {
        let item = self.manager.add_to_cart(cart, variant, quantity).await?;
        self.cart_changed(cart, CartChange::Added);
        Ok(item)
    }

    async fn update_cart_item(
        &self,
        cart: &Cart,
        item: &CartItem,
        quantity: i64,
    ) -> Result<Option<CartItem>, ShopsError> {
        let updated = self.manager.update_cart_item(cart, item, quantity).await?;
        let change = if updated.is_some() {
            CartChange::Updated
        } else {
            CartChange::Removed
        };
        self.cart_changed(cart, change);
        Ok(updated)
    }

    async fn remove_from_cart(&self, cart: &Cart, item: &CartItem) -> Result<(), ShopsError> {
        self.manager.remove_from_cart(cart, item).await?;
        self.cart_changed(cart, CartChange::Removed);
        Ok(())
    }

    async fn clear_cart(&self, cart: &Cart) -> Result<Cart, ShopsError> {
        let cleared = self.manager.clear_cart(cart).await?;
        self.cart_changed(cart, CartChange::Cleared);
        Ok(cleared)
    }

    async fn place_order(&self, cart: &Cart, data: PlaceOrderData) -> Result<Order, ShopsError> {
        let order = self.manager.place_order(cart, data.clone()).await?;
        self.with(|recorded| {
            recorded.placed.push(PlacedOrder {
                cart: cart.clone(),
                data,
                order: order.clone(),
            });
        });
        Ok(order)
    }

    async fn transition(&self, order: &Order, to: Status) -> Result<Order, ShopsError> {
        let moved = self.manager.transition(order, to).await?;
        self.with(|recorded| recorded.transitioned.push((order.clone(), to)));
        Ok(moved)
    }

    async fn charge(&self, order: &Order) -> Result<PaymentResult, ShopsError> {
        let result = self.manager.charge(order).await?;
        self.with(|recorded| {
            recorded.charged.push(ChargedOrder {
                order: order.clone(),
                result: result.clone(),
            });
        });
        Ok(result)
    }

    async fn adjust_stock(
        &self,
        variant: &ProductVariant,
        delta: i64,
        reason: StockReason,
        reference: Option<&ModelRef>,
        note: Option<&str>,
    ) -> Result<StockAdjustment, ShopsError> {
        let adjustment = self
            .manager
            .adjust_stock(variant, delta, reason, reference, note)
            .await?;
        self.with(|recorded| {
            recorded.adjusted.push(AdjustedStock {
                variant: variant.clone(),
                delta,
                reason,
                reference: reference.cloned(),
            });
        });
        Ok(adjustment)
    }

    async fn quote_shipping(&self, order: &Order, destination: &Address) -> Result<Money, ShopsError> {
        self.manager.quote_shipping(order, destination).await
    }

    async fn apply_store_credit(&self, order: &Order, amount: Option<&Money>) -> Result<Money, ShopsError> {
        self.manager.apply_store_credit(order, amount).await
    }

    async fn restore_store_credit(&self, order: &Order) -> Result<Option<Money>, ShopsError> {
        self.manager.restore_store_credit(order).await
    }
}
