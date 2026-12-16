use credits_for_rust_laravel::credits_for;
use money_for_rust_laravel::Money;

use crate::actions::creditable;
use crate::config::ShopsConfig;
use crate::error::ShopsError;
use crate::models::Order;

/// With `SHOPS_REFUND_TO_STORE_CREDIT`, grants a refunded order's final price back to its
/// creditable buyer's store-credit bucket, less the store credit the refund already returned
/// from the order (on every refund, the setting on or off), so the buyer gets the total back
/// once and never the credit share twice. A bucket not denominated in the order's currency is
/// skipped with a warning: the refund goes through without it. It runs inside the refund's
/// transaction, so any other failure rolls the refund back and leaves it to retry.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct GrantStoreCreditOnRefund;

impl GrantStoreCreditOnRefund {
    pub(crate) const fn new() -> Self {
        Self
    }

    pub(crate) async fn execute(&self, order: &Order, returned: Option<&Money>) -> Result<(), ShopsError> {
        let config = ShopsConfig::current();
        if !config.refund_to_store_credit {
            return Ok(());
        }
        let Some(customer) = order.customer().filter(|customer| creditable(Some(customer))) else {
            return Ok(());
        };
        let mut total = order.price().await?.final_price()?;
        if let Some(returned) = returned.filter(|returned| returned.currency() == total.currency()) {
            total = total.subtract(returned)?;
        }
        if !total.is_positive() {
            return Ok(());
        }
        let bucket = config.store_credit_bucket();
        let wallet = credits_for(customer).bucket(bucket.clone());
        let currency = wallet.currency().await?;
        if currency.as_ref() != Some(total.currency()) {
            tracing::warn!(
                order = %order.number,
                bucket = %bucket,
                bucket_currency = currency.as_ref().map(|currency| currency.code().to_owned()),
                order_currency = %total.currency().code(),
                "Store-credit refund skipped: the bucket is not denominated in the order currency."
            );
            return Ok(());
        }
        let description = format!("Store credit refund for order {}", order.number);
        wallet.modify_money(&total, Some(&description), None).await?;
        Ok(())
    }
}
