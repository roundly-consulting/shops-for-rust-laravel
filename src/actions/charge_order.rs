use crate::actions::{ApplyStoreCredit, TransitionOrderStatus, creditable, lock_order};
use crate::config::ShopsConfig;
use crate::enums::Status;
use crate::error::{ShopsError, framework};
use crate::models::Order;
use crate::payments::PaymentResult;

/// Carries a declined result out of the charge's transaction, so it rolls back (returning the
/// store credit the attempt applied). It never leaves the action.
#[derive(Debug, thiserror::Error)]
#[error("The payment gateway declined the charge.")]
struct DeclinedCharge(PaymentResult);

/// Charges an order through the bound [`PaymentGateway`](crate::PaymentGateway).
///
/// The whole charge runs in one transaction under the order's row lock, re-reading the order
/// first: only a `New` or `InProgress` order is chargeable, so a paid, fulfilled, canceled or
/// refunded one (a double-clicked second charge, a stale copy) is refused with no store credit
/// debited and the gateway never called. With `SHOPS_ALLOW_STORE_CREDIT` and a creditable buyer,
/// store credit pays first and the gateway charges the rest; a zero balance skips the gateway. On
/// success the order moves to `Paid` (through `InProgress` when it is `New`); a decline rolls
/// everything back and comes back as the failed result.
#[derive(Clone, Copy, Debug, Default)]
pub struct ChargeOrder;

impl ChargeOrder {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Charges `order`; the payment result (a decline is a result, not an error).
    ///
    /// # Errors
    ///
    /// [`ShopsError::IllegalStatusTransition`] when the order is not `New` or `InProgress`, or
    /// the gateway's error.
    pub async fn execute(&self, order: &Order) -> Result<PaymentResult, ShopsError> {
        let outcome = Box::pin(laravel::db::transaction(async move |_tx| Box::pin(charge(order)).await)).await;
        match outcome {
            Ok(result) => Ok(result),
            Err(error) => match error.downcast_ref::<DeclinedCharge>() {
                Some(DeclinedCharge(result)) => Ok(result.clone()),
                None => Err(ShopsError::lift(error)),
            },
        }
    }
}

async fn charge(order: &Order) -> laravel::Result<PaymentResult> {
    let current = lock_order(order.id)
        .await
        .map_err(framework)?
        .unwrap_or_else(|| order.clone());
    let status = current.status;
    if !matches!(status, Status::New | Status::InProgress) {
        return Err(framework(ShopsError::IllegalStatusTransition {
            from: status,
            to: Status::Paid,
        }));
    }
    let mut current = current;
    if ShopsConfig::current().allow_store_credit
        && current.store_credit_applied_minor.is_none()
        && creditable(current.customer().as_ref())
    {
        ApplyStoreCredit::new()
            .execute(&current, None)
            .await
            .map_err(framework)?;
        current = current.reload().await.map_err(framework)?;
    }
    let due = current.gateway_amount().await.map_err(framework)?;
    let result = if due.is_zero() {
        PaymentResult::success(due, None)
    } else {
        let gateway = crate::services::payment_gateway().await.map_err(framework)?;
        gateway.charge(&current).await.map_err(framework)?
    };
    if !result.successful {
        // Roll back the store credit this attempt applied: nothing was paid.
        return Err(laravel::Error::from(DeclinedCharge(result)));
    }
    let transition = TransitionOrderStatus::new();
    if status == Status::New {
        current = Box::pin(transition.execute(&current, Status::InProgress))
            .await
            .map_err(framework)?;
    }
    Box::pin(transition.execute(&current, Status::Paid))
        .await
        .map_err(framework)?;
    Ok(result)
}
