use credits_for_rust_laravel::credits_for;
use laravel::model::update;
use money_for_rust_laravel::{Money, MoneyColumns};

use crate::actions::{creditable, lock_order, transaction};
use crate::config::ShopsConfig;
use crate::enums::Status;
use crate::error::ShopsError;
use crate::models::Order;

/// Pays for an order with its buyer's store credit (a credits bucket denominated in the order's
/// currency, `SHOPS_STORE_CREDIT_BUCKET`), in full or in part: debits the lesser of the balance,
/// the order total and an optional cap, records the amount on the order and answers what the
/// gateway still has to charge. Only a `New` or `InProgress` order of a buyer registered as
/// creditable takes it; applying twice (also from a stale copy) is refused under the order's row
/// lock. The PHP `StoreCreditTender::apply`.
#[derive(Clone, Copy, Debug, Default)]
pub struct ApplyStoreCredit;

impl ApplyStoreCredit {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Applies the buyer's store credit to `order`, at most `amount`; the remainder to charge.
    ///
    /// # Errors
    ///
    /// [`ShopsError::IllegalStatusTransition`] for an order past `InProgress`,
    /// [`ShopsError::StoreCreditNotCreditable`] for a buyer not registered as creditable,
    /// [`ShopsError::StoreCreditAlreadyApplied`], [`ShopsError::StoreCreditBucketNotDenominated`],
    /// [`ShopsError::StoreCreditCurrencyMismatch`], [`ShopsError::StoreCreditNoBuyer`] for an order
    /// without a buyer, a money error for a cap in another currency.
    pub async fn execute(&self, order: &Order, amount: Option<&Money>) -> Result<Money, ShopsError> {
        if order.store_credit_applied_minor.is_some() {
            return Err(ShopsError::StoreCreditAlreadyApplied {
                number: order.number.clone(),
            });
        }
        chargeable(order.status)?;
        let Some(customer) = order.customer() else {
            return Err(ShopsError::StoreCreditNoBuyer {
                number: order.number.clone(),
            });
        };
        if !creditable(Some(&customer)) {
            // Restore would refuse it: debiting it here would lose the credit on a cancel.
            return Err(ShopsError::StoreCreditNotCreditable {
                number: order.number.clone(),
                customer,
            });
        }
        let total = order.price().await?.final_price()?;
        let bucket = ShopsConfig::current().store_credit_bucket();
        let wallet = credits_for(customer).bucket(bucket.clone());
        let Some(currency) = wallet.currency().await? else {
            return Err(ShopsError::StoreCreditBucketNotDenominated { bucket });
        };
        if &currency != total.currency() {
            return Err(ShopsError::StoreCreditCurrencyMismatch {
                bucket,
                bucket_currency: currency.code().to_owned(),
                order_currency: total.currency().code().to_owned(),
            });
        }
        let balance = wallet.money(None).await?;
        let cap = amount.unwrap_or(&total);
        let applied = Money::max([&Money::zero(total.currency())?, &Money::min([&total, &balance, cap])?])?;
        if applied.is_zero() {
            return Ok(total);
        }
        transaction(async || {
            // Re-check under the order's row lock: the copy may be stale.
            if let Some(stored) = lock_order(order.id).await? {
                if stored.store_credit_applied_minor.is_some() {
                    return Err(ShopsError::StoreCreditAlreadyApplied {
                        number: order.number.clone(),
                    });
                }
                chargeable(stored.status)?;
            }
            let description = format!("Store credit applied to order {}", order.number);
            wallet.modify_money(&applied.negate(), Some(&description), None).await?;
            let (minor, _) = MoneyColumns::write("store_credit_applied", &applied)?;
            let mut saved = order.clone();
            update!(saved {
                store_credit_applied_minor: Some(minor)
            })
            .await?;
            Ok(total.subtract(&applied)?)
        })
        .await
    }
}

/// Store credit pays only for an order that can still be charged (`New` or `InProgress`): no
/// later move hands back credit debited for a canceled, refunded or settled one.
const fn chargeable(status: Status) -> Result<(), ShopsError> {
    match status {
        Status::New | Status::InProgress => Ok(()),
        from => Err(ShopsError::IllegalStatusTransition { from, to: Status::Paid }),
    }
}
