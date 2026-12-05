use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::{
    AddToCart, AdjustStock, ApplyStoreCredit, ChargeOrder, ClearCart, PlaceOrder, QuoteShipping, RemoveFromCart,
    RestoreStoreCredit, TransitionOrderStatus, UpdateCartItem,
};
use crate::address::Address;
use crate::contract::ShopsApi;
use crate::data::PlaceOrderData;
use crate::enums::{Status, StockReason};
use crate::error::ShopsError;
use crate::models::{Cart, CartItem, Order, ProductVariant, StockAdjustment};
use crate::payments::PaymentResult;

/// The package's API: thin methods that run an action each.
#[derive(Debug, Clone, Copy, Default)]
pub struct ShopsManager;

#[async_trait]
impl ShopsApi for ShopsManager {
    async fn add_to_cart(&self, cart: &Cart, variant: &ProductVariant, quantity: i64) -> Result<CartItem, ShopsError> {
        AddToCart::new().execute(cart, variant, quantity).await
    }

    async fn update_cart_item(
        &self,
        cart: &Cart,
        item: &CartItem,
        quantity: i64,
    ) -> Result<Option<CartItem>, ShopsError> {
        UpdateCartItem::new().execute(cart, item, quantity).await
    }

    async fn remove_from_cart(&self, cart: &Cart, item: &CartItem) -> Result<(), ShopsError> {
        RemoveFromCart::new().execute(cart, item).await
    }

    async fn clear_cart(&self, cart: &Cart) -> Result<Cart, ShopsError> {
        ClearCart::new().execute(cart).await
    }

    async fn place_order(&self, cart: &Cart, data: PlaceOrderData) -> Result<Order, ShopsError> {
        Box::pin(PlaceOrder::new().execute(cart, data)).await
    }

    async fn transition(&self, order: &Order, to: Status) -> Result<Order, ShopsError> {
        Box::pin(TransitionOrderStatus::new().execute(order, to)).await
    }

    async fn charge(&self, order: &Order) -> Result<PaymentResult, ShopsError> {
        Box::pin(ChargeOrder::new().execute(order)).await
    }

    async fn adjust_stock(
        &self,
        variant: &ProductVariant,
        delta: i64,
        reason: StockReason,
        reference: Option<&ModelRef>,
        note: Option<&str>,
    ) -> Result<StockAdjustment, ShopsError> {
        AdjustStock::new()
            .execute(variant, delta, reason, reference, note)
            .await
    }

    async fn quote_shipping(&self, order: &Order, destination: &Address) -> Result<Money, ShopsError> {
        QuoteShipping::new().execute(order, destination).await
    }

    async fn apply_store_credit(&self, order: &Order, amount: Option<&Money>) -> Result<Money, ShopsError> {
        ApplyStoreCredit::new().execute(order, amount).await
    }

    async fn restore_store_credit(&self, order: &Order) -> Result<Option<Money>, ShopsError> {
        RestoreStoreCredit::new().execute(order).await
    }
}
