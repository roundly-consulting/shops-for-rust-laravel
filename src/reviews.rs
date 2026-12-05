//! Verified purchases: whether a review's author bought the product.

use laravel::db::col;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::ShopsError;
use crate::models::{Order, OrderItem, Product};

/// Decides whether a review by `author` is flagged as a verified purchase
/// ([`Product::review`](crate::Product::review)). Bind your own as
/// `Arc<dyn VerifiedPurchaseResolver>` in `with_services`, or pick a bundled one with
/// `SHOPS_VERIFIED_PURCHASE_RESOLVER`.
#[async_trait]
pub trait VerifiedPurchaseResolver: Send + Sync {
    /// Whether `author` bought `product`.
    async fn verified(&self, author: &ModelRef, product: &Product) -> Result<bool, ShopsError>;
}

/// Never verifies (the default).
#[derive(Clone, Copy, Debug, Default)]
pub struct NullVerifiedPurchaseResolver;

#[async_trait]
impl VerifiedPurchaseResolver for NullVerifiedPurchaseResolver {
    async fn verified(&self, _author: &ModelRef, _product: &Product) -> Result<bool, ShopsError> {
        Ok(false)
    }
}

/// Verifies an author with a paid and fulfilled order (a kept one, through its `customer`)
/// holding the product.
#[derive(Clone, Copy, Debug, Default)]
pub struct DatabaseVerifiedPurchaseResolver;

#[async_trait]
impl VerifiedPurchaseResolver for DatabaseVerifiedPurchaseResolver {
    async fn verified(&self, author: &ModelRef, product: &Product) -> Result<bool, ShopsError> {
        // One EXISTS query with the author's paid and fulfilled orders as a subquery (the PHP
        // `whereHas`): no order is loaded, and no id list grows with the author's history.
        let orders = laravel::db::table("orders").select(["orders.id"]).filter(
            Order::for_customer(author)
                & Order::kept()
                & col("orders.paid_at").is_not_null()
                & col("orders.fulfilled_at").is_not_null(),
        );
        Ok(OrderItem::query()
            .filter(OrderItem::product_id.eq(Some(product.id)) & OrderItem::order_id.is_in(orders) & OrderItem::kept())
            .exists()
            .await?)
    }
}
