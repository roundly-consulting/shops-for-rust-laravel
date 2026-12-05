//! The package's listeners: the default variant of a new product, and store credit for a
//! refund.

use laravel::event::{Event, listener};
use laravel::model::Created;

use crate::error::framework;
use crate::events::OrderRefunded;
use crate::models::Product;

/// A new product gets its default variant in the same transaction (the PHP `created` listener of
/// `HasVariants`). A quiet create skips it, as Eloquent's does.
#[listener(at_dispatch)]
async fn create_default_variant(event: Event<Created<Product>>) -> laravel::Result<()> {
    event.model.ensure_default_variant().await.map_err(framework)
}

/// With `SHOPS_REFUND_TO_STORE_CREDIT`, a refunded order's final price goes back to its creditable
/// buyer's store-credit bucket (the PHP `GrantStoreCreditOnRefund`).
#[listener]
async fn grant_store_credit_on_refund(event: Event<OrderRefunded>) -> laravel::Result<()> {
    crate::actions::GrantStoreCreditOnRefund::new()
        .execute(&event.order)
        .await
        .map_err(framework)
}
