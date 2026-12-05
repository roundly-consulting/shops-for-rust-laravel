//! The use cases, one struct each, with the PHP twin's names. `AddOrderItem`, `ReserveStock`,
//! `ReleaseStock` and `GrantStoreCreditOnRefund` are checkout / status-machine building blocks
//! (`@internal` in PHP) and stay inside the crate.

mod add_order_item;
mod add_to_cart;
mod adjust_stock;
mod apply_store_credit;
mod charge_order;
mod clear_cart;
mod grant_store_credit_on_refund;
mod place_order;
mod quote_shipping;
mod release_stock;
mod remove_from_cart;
mod reserve_stock;
mod restore_store_credit;
mod transition_order_status;
mod update_cart_item;

pub(crate) use add_order_item::AddOrderItem;
pub use add_to_cart::AddToCart;
pub use adjust_stock::AdjustStock;
pub use apply_store_credit::ApplyStoreCredit;
pub use charge_order::ChargeOrder;
pub use clear_cart::ClearCart;
pub(crate) use grant_store_credit_on_refund::GrantStoreCreditOnRefund;
pub use place_order::PlaceOrder;
pub use quote_shipping::QuoteShipping;
pub(crate) use release_stock::ReleaseStock;
pub use remove_from_cart::RemoveFromCart;
pub(crate) use reserve_stock::ReserveStock;
pub use restore_store_credit::RestoreStoreCredit;
pub use transition_order_status::TransitionOrderStatus;
pub use update_cart_item::UpdateCartItem;

use laravel::db;

use crate::error::{ShopsError, framework};

/// Runs `work` in a transaction (a savepoint inside an outer one); its package error comes back
/// as it was.
pub(crate) async fn transaction<T>(work: impl AsyncFnOnce() -> Result<T, ShopsError>) -> Result<T, ShopsError> {
    db::transaction(async move |_tx| work().await.map_err(framework))
        .await
        .map_err(ShopsError::lift)
}

/// The order row as stored now, under its row lock (none once it is gone).
pub(crate) async fn lock_order(id: i64) -> Result<Option<crate::models::Order>, ShopsError> {
    Ok(crate::models::Order::query()
        .filter(crate::models::Order::id.eq(id))
        .lock_for_update()
        .first()
        .await?)
}

/// Whether `customer` holds store credit (the PHP `instanceof Creditable`).
pub(crate) fn creditable(customer: Option<&package_toolkit_for_rust_laravel::reference::ModelRef>) -> bool {
    customer.is_some_and(|customer| crate::ShopsConfig::current().is_creditable(&customer.kind))
}
