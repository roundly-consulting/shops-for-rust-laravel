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
/// as it was. When the transaction committed but after-commit work failed (a host's listener of a
/// model event), the error is reported and the committed value returned: the write happened, and
/// an error would invite a retry that books it twice.
pub(crate) async fn transaction<T>(work: impl AsyncFnOnce() -> Result<T, ShopsError>) -> Result<T, ShopsError> {
    let mut value = None;
    // Boxed once here: 0.3's transaction futures are large enough to trip `large_futures` at
    // every action that awaits this helper.
    let outcome = Box::pin(db::transaction(async |_tx| {
        value = Some(work().await.map_err(framework)?);
        Ok(())
    }))
    .await;
    committed(outcome, value)
}

/// The value a transaction committed, see [`transaction`].
pub(crate) fn committed<T>(outcome: laravel::Result<()>, value: Option<T>) -> Result<T, ShopsError> {
    match outcome {
        Ok(()) => {}
        Err(error) if value.is_some() && error.is::<db::AfterCommitError>() => laravel::report(error),
        Err(error) => return Err(ShopsError::lift(error)),
    }
    value.ok_or_else(|| ShopsError::Framework(laravel::Error::msg("the transaction committed no value")))
}

/// Dispatches `event` once the outermost transaction commits (at once outside one), like the PHP
/// twin's after-commit events. A listener's failure is reported, never returned: the write has
/// committed, so an error would invite a retry that books it twice, and the events after it
/// still fire.
pub(crate) fn fire<E: Send + Sync + 'static>(
    event: E,
) -> std::pin::Pin<Box<dyn Future<Output = Result<(), ShopsError>> + Send>> {
    Box::pin(async move {
        db::after_commit(move || async move {
            if let Err(error) = laravel::event::dispatch(event).await {
                laravel::report(error);
            }
            Ok(())
        })
        .await?;
        Ok(())
    })
}

/// The variants of `variant_ids` locked for update in ascending key order (none for a missing
/// one): every checkout, cancel and fulfilment takes its variant locks in the same order, so two
/// of them holding the same variants in opposite line order never deadlock.
pub(crate) async fn lock_variants(variant_ids: impl IntoIterator<Item = i64>) -> Result<(), ShopsError> {
    let mut ids: Vec<i64> = variant_ids.into_iter().collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Ok(());
    }
    crate::models::ProductVariant::query()
        .filter(crate::models::ProductVariant::id.is_in(ids))
        .order_by(crate::models::ProductVariant::id.asc())
        .lock_for_update()
        .get()
        .await?;
    Ok(())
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
