use credits_for_rust_laravel::credits_for;
use laravel::model::update;
use laravel::numeric::Decimal;
use money_for_rust_laravel::Money;

use crate::actions::{creditable, lock_order, transaction};
use crate::config::ShopsConfig;
use crate::error::ShopsError;
use crate::models::Order;

/// Hands the store credit applied to an order back to its buyer's bucket and clears it on the
/// order. The amount is read under the order's row lock, so a stale copy returns exactly what is
/// stored and a second call returns nothing. Canceling or refunding an order runs it. A buyer that is not
/// creditable keeps the amount on the order (logged) for a manual fix. The PHP
/// `StoreCreditTender::restore`.
#[derive(Clone, Copy, Debug, Default)]
pub struct RestoreStoreCredit;

impl RestoreStoreCredit {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Returns `order`'s applied store credit; the amount returned, none when there was none.
    ///
    /// # Errors
    ///
    /// The credits package's error, or a database error.
    pub async fn execute(&self, order: &Order) -> Result<Option<Money>, ShopsError> {
        transaction(async || {
            let stored = lock_order(order.id).await?.unwrap_or_else(|| order.clone());
            let applied = stored.store_credit_applied()?;
            let Some(applied) = applied.filter(Money::is_positive) else {
                return Ok(None);
            };
            let customer = stored.customer();
            let Some(customer) = customer.filter(|customer| creditable(Some(customer))) else {
                tracing::warn!(
                    order = %stored.number,
                    store_credit_applied = %applied,
                    "Store credit not returned: the order's buyer is not creditable."
                );
                return Ok(None);
            };
            let description = format!("Store credit returned from order {}", stored.number);
            credits_for(customer)
                .bucket(ShopsConfig::current().store_credit_bucket())
                .modify_money(&applied, Some(&description), None)
                .await?;
            update!(Order::query().filter(Order::id.eq(order.id)) {
                store_credit_applied_minor: None::<Decimal>,
            })
            .await?;
            Ok(Some(applied))
        })
        .await
    }
}
