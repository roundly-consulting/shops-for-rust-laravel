//! The scoped handles (the PHP `Shops::cart($cart)`, `::order($order)`, `::inventory($variant)`
//! and `::coupons()`): every state change goes through the API, so a fake sees it.

use std::fmt;

use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::address::Address;
use crate::contract::ShopsApi;
use crate::data::PlaceOrderData;
use crate::discounts::DiscountResult;
use crate::enums::{Status, StockReason};
use crate::error::ShopsError;
use crate::models::{Cart, CartItem, Order, OrderItem, ProductVariant, StockAdjustment};
use crate::payments::PaymentResult;
use crate::pricing::Price;

impl dyn ShopsApi {
    /// One cart: add, update and remove lines, clear it, price it and check it out.
    pub fn cart(&self, cart: &Cart) -> CartHandle<'_> {
        CartHandle {
            api: self,
            cart: cart.clone(),
        }
    }

    /// One order: move it through its statuses, charge it, quote its shipping and pay it with
    /// store credit.
    pub fn order(&self, order: &Order) -> OrderHandle<'_> {
        OrderHandle {
            api: self,
            order: order.clone(),
        }
    }

    /// One variant's stock: receive deliveries, book returns, correct it and read what is
    /// available.
    pub fn inventory(&self, variant: &ProductVariant) -> InventoryHandle<'_> {
        InventoryHandle {
            api: self,
            variant: variant.clone(),
        }
    }

    /// Coupon previews against a goods subtotal.
    pub fn coupons(&self) -> CouponsHandle<'_> {
        CouponsHandle { api: self }
    }
}

/// One cart. Lines of another cart are refused.
pub struct CartHandle<'a> {
    api: &'a dyn ShopsApi,
    cart: Cart,
}

impl fmt::Debug for CartHandle<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CartHandle")
            .field("cart", &self.cart.id)
            .finish_non_exhaustive()
    }
}

impl CartHandle<'_> {
    /// Adds `quantity` of `variant`, snapshotting its price; a variant already in the cart
    /// increments its line.
    ///
    /// # Errors
    ///
    /// [`ShopsError::InvalidQuantity`] when the quantity (or the merged line) is not 1..=32767, a
    /// money error for a variant in another currency.
    pub async fn add(&self, variant: &ProductVariant, quantity: i64) -> Result<CartItem, ShopsError> {
        self.api.add_to_cart(&self.cart, variant, quantity).await
    }

    /// Sets a line's quantity; 0 removes it and answers none.
    ///
    /// # Errors
    ///
    /// [`ShopsError::ForeignItem`] for a line of another cart, [`ShopsError::InvalidQuantity`]
    /// below 0 or above 32767.
    pub async fn update(&self, item: &CartItem, quantity: i64) -> Result<Option<CartItem>, ShopsError> {
        self.api.update_cart_item(&self.cart, item, quantity).await
    }

    /// Removes a line.
    ///
    /// # Errors
    ///
    /// [`ShopsError::ForeignItem`] for a line of another cart.
    pub async fn remove(&self, item: &CartItem) -> Result<(), ShopsError> {
        self.api.remove_from_cart(&self.cart, item).await
    }

    /// Removes every line; the cart stays.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn clear(&self) -> Result<Cart, ShopsError> {
        self.api.clear_cart(&self.cart).await
    }

    /// The cart's price; `coupon_code` (default: the cart's own) previews a discount without
    /// recording a redemption.
    ///
    /// # Errors
    ///
    /// A database or money error.
    pub async fn price(&self, coupon_code: Option<&str>) -> Result<Price, ShopsError> {
        self.cart.price(coupon_code).await
    }

    /// The goods subtotal before any discount.
    ///
    /// # Errors
    ///
    /// A database or money error.
    pub async fn subtotal(&self) -> Result<Money, ShopsError> {
        self.cart.subtotal().await
    }

    /// Turns the cart into a placed order (see [`PlaceOrder`](crate::actions::PlaceOrder)).
    ///
    /// # Errors
    ///
    /// [`ShopsError::CheckoutRefused`], [`ShopsError::InsufficientStock`]; nothing is written then.
    pub async fn checkout(&self, data: PlaceOrderData) -> Result<Order, ShopsError> {
        self.api.place_order(&self.cart, data).await
    }
}

/// One order. Every transition is checked against the status map under the order's row lock.
pub struct OrderHandle<'a> {
    api: &'a dyn ShopsApi,
    order: Order,
}

impl fmt::Debug for OrderHandle<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OrderHandle")
            .field("order", &self.order.number)
            .finish_non_exhaustive()
    }
}

impl OrderHandle<'_> {
    /// Moves the order to `to`; the order as saved.
    ///
    /// # Errors
    ///
    /// [`ShopsError::IllegalStatusTransition`].
    pub async fn transition(&self, to: Status) -> Result<Order, ShopsError> {
        self.api.transition(&self.order, to).await
    }

    /// Cancels the order: its reservation and store credit come back.
    ///
    /// # Errors
    ///
    /// [`ShopsError::IllegalStatusTransition`].
    pub async fn cancel(&self) -> Result<Order, ShopsError> {
        self.transition(Status::Canceled).await
    }

    /// Marks the order refunded (with `SHOPS_REFUND_TO_STORE_CREDIT`, its total goes back as
    /// store credit).
    ///
    /// # Errors
    ///
    /// [`ShopsError::IllegalStatusTransition`].
    pub async fn refund(&self) -> Result<Order, ShopsError> {
        self.transition(Status::Refunded).await
    }

    /// Marks the order fulfilled: its reservation becomes a sale.
    ///
    /// # Errors
    ///
    /// [`ShopsError::IllegalStatusTransition`], [`ShopsError::InsufficientStock`].
    pub async fn fulfil(&self) -> Result<Order, ShopsError> {
        self.transition(Status::Fulfilled).await
    }

    /// Charges the order: store credit first (when enabled), the rest through the gateway. A
    /// successful charge moves it to `Paid`; a decline leaves it as it was.
    ///
    /// # Errors
    ///
    /// [`ShopsError::IllegalStatusTransition`] for an order that is not `New` or `InProgress`.
    pub async fn charge(&self) -> Result<PaymentResult, ShopsError> {
        self.api.charge(&self.order).await
    }

    /// What shipping the order to `to` costs, through the bound shipping method.
    ///
    /// # Errors
    ///
    /// The shipping method's error.
    pub async fn quote_shipping(&self, to: &Address) -> Result<Money, ShopsError> {
        self.api.quote_shipping(&self.order, to).await
    }

    /// Pays for the order with its buyer's store credit, at most `amount` (the PHP
    /// `StoreCreditTender::apply`); the remainder still to charge.
    ///
    /// # Errors
    ///
    /// As [`ApplyStoreCredit`](crate::actions::ApplyStoreCredit::execute).
    pub async fn apply_store_credit(&self, amount: Option<&Money>) -> Result<Money, ShopsError> {
        self.api.apply_store_credit(&self.order, amount).await
    }

    /// Hands the store credit applied to the order back (the PHP `StoreCreditTender::restore`);
    /// the amount returned.
    ///
    /// # Errors
    ///
    /// The credits package's error.
    pub async fn restore_store_credit(&self) -> Result<Option<Money>, ShopsError> {
        self.api.restore_store_credit(&self.order).await
    }
}

/// One variant's stock. Every change writes an auditable ledger row under the variant's row lock
/// and fires [`StockAdjusted`](crate::events::StockAdjusted).
pub struct InventoryHandle<'a> {
    api: &'a dyn ShopsApi,
    variant: ProductVariant,
}

impl fmt::Debug for InventoryHandle<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InventoryHandle")
            .field("variant", &self.variant.sku)
            .finish_non_exhaustive()
    }
}

impl InventoryHandle<'_> {
    /// Books a delivery: on-hand stock goes up by `quantity`.
    ///
    /// # Errors
    ///
    /// [`ShopsError::InvalidQuantity`] when the quantity is not positive.
    pub async fn receive(
        &self,
        quantity: i64,
        reference: Option<&ModelRef>,
        note: Option<&str>,
    ) -> Result<StockAdjustment, ShopsError> {
        self.api
            .adjust_stock(&self.variant, quantity, StockReason::Received, reference, note)
            .await
    }

    /// Books a customer return: on-hand stock goes up by `quantity`. With `order`, the variant
    /// must be one of its lines (and the ledger row points at it).
    ///
    /// # Errors
    ///
    /// [`ShopsError::ForeignItem`] when the order never held the variant,
    /// [`ShopsError::InvalidQuantity`] when the quantity is not positive.
    pub async fn returned_from(
        &self,
        quantity: i64,
        order: &Order,
        note: Option<&str>,
    ) -> Result<StockAdjustment, ShopsError> {
        self.returned(quantity, Some(&order.model_ref()), note).await
    }

    /// Books a customer return: on-hand stock goes up by `quantity`. A reference to an order is
    /// checked as [`returned_from`](Self::returned_from) checks it.
    ///
    /// # Errors
    ///
    /// [`ShopsError::ForeignItem`] when a referenced order never held the variant,
    /// [`ShopsError::NotFound`] when it doesn't exist, [`ShopsError::InvalidQuantity`] when the
    /// quantity is not positive.
    pub async fn returned(
        &self,
        quantity: i64,
        reference: Option<&ModelRef>,
        note: Option<&str>,
    ) -> Result<StockAdjustment, ShopsError> {
        if let Some(reference) = reference.filter(|reference| reference.kind == "order") {
            let id = reference
                .int_key()
                .ok_or_else(|| ShopsError::UnsupportedKey(reference.clone()))?;
            // A trashed order still answers for its lines, as PHP checks the order it is given.
            let Some(order) = Order::query().filter(Order::id.eq(id)).first().await? else {
                return Err(ShopsError::NotFound {
                    model: "order",
                    key: id,
                });
            };
            let held = OrderItem::query()
                .filter(
                    OrderItem::order_id.eq(order.id)
                        & OrderItem::product_variant_id.eq(Some(self.variant.id))
                        & OrderItem::kept(),
                )
                .exists()
                .await?;
            if !held {
                return Err(ShopsError::not_on_order(&self.variant.sku, &order.number));
            }
        }
        self.api
            .adjust_stock(&self.variant, quantity, StockReason::Returned, reference, note)
            .await
    }

    /// Any signed adjustment for `reason` (a manual correction, by default, may go either way).
    ///
    /// # Errors
    ///
    /// [`ShopsError::InvalidQuantity`] for a zero delta or one against the reason's sign,
    /// [`ShopsError::InsufficientStock`] when a decrement would take a tracked variant below zero.
    pub async fn adjust(
        &self,
        delta: i64,
        reason: Option<StockReason>,
        reference: Option<&ModelRef>,
        note: Option<&str>,
    ) -> Result<StockAdjustment, ShopsError> {
        self.api
            .adjust_stock(
                &self.variant,
                delta,
                reason.unwrap_or(StockReason::Manual),
                reference,
                note,
            )
            .await
    }

    /// On-hand stock minus what placed orders hold, as stored now.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn available(&self) -> Result<i64, ShopsError> {
        Ok(self.variant.reload().await?.available_stock())
    }

    /// Whether `quantity` can be sold now (always for an untracked variant), as stored now.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn in_stock(&self, quantity: i64) -> Result<bool, ShopsError> {
        Ok(self.variant.reload().await?.in_stock(quantity))
    }
}

/// Coupons as the shop sees them. Redemption happens at checkout; this side only previews.
pub struct CouponsHandle<'a> {
    api: &'a dyn ShopsApi,
}

impl fmt::Debug for CouponsHandle<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("CouponsHandle").finish_non_exhaustive()
    }
}

impl CouponsHandle<'_> {
    /// What `code` would take off `goods` (and whether it grants free shipping); an unknown or
    /// non-redeemable code previews as zero. Records no redemption.
    ///
    /// # Errors
    ///
    /// The discount resolver's error.
    pub async fn preview(&self, code: &str, goods: &Money) -> Result<DiscountResult, ShopsError> {
        self.api.preview_coupon(code, goods).await
    }
}
