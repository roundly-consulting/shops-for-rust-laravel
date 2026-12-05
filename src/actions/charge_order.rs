use laravel::model::update;

use crate::actions::{ApplyStoreCredit, TransitionOrderStatus, committed, creditable, lock_order, transaction};
use crate::config::ShopsConfig;
use crate::enums::Status;
use crate::error::{ShopsError, framework};
use crate::models::{Order, now};
use crate::payments::PaymentResult;

/// Carries a declined result out of the charge's transaction, so it rolls back (returning the
/// store credit the attempt applied). It never leaves the action.
#[derive(Debug, thiserror::Error)]
#[error("The payment gateway declined the charge.")]
struct DeclinedCharge(PaymentResult);

/// How a charge's transaction ended.
enum Charged {
    /// The order is paid.
    Settled(PaymentResult),
    /// The money was taken and recorded on the order, but moving it to `Paid` failed: the
    /// record commits, so a retry settles without charging again.
    Unsettled(ShopsError),
}

/// Charges an order through the bound [`PaymentGateway`](crate::PaymentGateway).
///
/// The whole charge runs in one transaction under the order's row lock, re-reading the order
/// first: only a `New` or `InProgress` order is chargeable, so a paid, fulfilled, canceled or
/// refunded one (a double-clicked second charge, a stale copy) is refused with no store credit
/// debited and the gateway never called. With `SHOPS_ALLOW_STORE_CREDIT` and a creditable buyer,
/// store credit pays first and the gateway charges the rest; a zero balance skips the gateway. A
/// decline rolls everything back and comes back as the failed result.
///
/// A successful gateway charge is recorded on the order (`charged_at`, `payment_reference`)
/// before the order moves to `Paid` (through `InProgress` when it is `New`), and that move runs in
/// a savepoint: when it fails, the record and the applied store credit still commit and the error
/// comes back. A retried charge of a recorded order settles it without calling the gateway again,
/// answering the recorded reference. Listeners run after the commit; one that fails is reported,
/// never returned.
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
    /// [`ShopsError::IllegalStatusTransition`] when the order is not `New` or `InProgress`, the
    /// gateway's error, or what moving the order to `Paid` failed with (the charge is recorded
    /// then, and a retry settles it without charging again).
    pub async fn execute(&self, order: &Order) -> Result<PaymentResult, ShopsError> {
        let mut value = None;
        let outcome = Box::pin(laravel::db::transaction(async |_tx| {
            value = Some(Box::pin(charge(order)).await?);
            Ok(())
        }))
        .await;
        if let Err(error) = &outcome
            && let Some(DeclinedCharge(result)) = error.downcast_ref::<DeclinedCharge>()
        {
            return Ok(result.clone());
        }
        match committed(outcome, value)? {
            Charged::Settled(result) => Ok(result),
            Charged::Unsettled(error) => Err(error),
        }
    }
}

async fn charge(order: &Order) -> laravel::Result<Charged> {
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
    if current.charged_at.is_some() {
        // An earlier attempt took the money and recorded it, then failed to settle.
        let due = current.gateway_amount().await.map_err(framework)?;
        let result = PaymentResult::success(due, current.payment_reference.clone());
        return Ok(Box::pin(settle(&current, status, result)).await);
    }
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
    if !result.amount.is_zero() {
        // The money is taken: record it before anything else can fail.
        update!(current {
            charged_at: Some(now()),
            payment_reference: result.reference.clone(),
        })
        .await?;
    }
    Ok(Box::pin(settle(&current, status, result)).await)
}

/// Moves the charged order to `Paid` in a savepoint, so a failure leaves the charge record.
async fn settle(order: &Order, status: Status, result: PaymentResult) -> Charged {
    let settled = Box::pin(transaction(async || {
        let transition = TransitionOrderStatus::new();
        let mut current = order.clone();
        if status == Status::New {
            current = Box::pin(transition.execute(&current, Status::InProgress)).await?;
        }
        Box::pin(transition.execute(&current, Status::Paid)).await?;
        Ok(())
    }))
    .await;
    match settled {
        Ok(()) => Charged::Settled(result),
        Err(error) => Charged::Unsettled(error),
    }
}
