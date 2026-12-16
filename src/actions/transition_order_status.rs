use laravel::model::update;

use crate::actions::{GrantStoreCreditOnRefund, ReleaseStock, RestoreStoreCredit, fire, lock_order, transaction};
use crate::enums::Status;
use crate::error::ShopsError;
use crate::events::{OrderCanceled, OrderFulfilled, OrderPaid, OrderRefunded, OrderStatusChanged};
use crate::models::{Order, now};

/// Moves an order to a new status: checks the transition map against the status read under the
/// order's row lock (so two requests never both make the same move), stamps the status's
/// timestamp, settles stock (cancel and a paid-but-unfulfilled refund release it, fulfil sells
/// it), hands applied store credit back on cancel and on every refund (whatever
/// `SHOPS_REFUND_TO_STORE_CREDIT` says), grants the rest of a refund's total as store credit (with
/// that setting) in the same transaction, and fires [`OrderStatusChanged`] plus
/// the status's own event once it commits. A move that fails changes nothing; a failing listener
/// is reported, never returned (the move happened), and the events after it still fire.
#[derive(Clone, Copy, Debug, Default)]
pub struct TransitionOrderStatus;

impl TransitionOrderStatus {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Moves `order` to `to`; the order as saved.
    ///
    /// # Errors
    ///
    /// [`ShopsError::IllegalStatusTransition`] for a move the map doesn't allow, or what settling
    /// the stock fails with.
    pub async fn execute(&self, order: &Order, to: Status) -> Result<Order, ShopsError> {
        let (saved, from) = Box::pin(transaction(async || {
            let from = lock_order(order.id).await?.map_or(order.status, |stored| stored.status);
            if !from.can_transition_to(to) {
                return Err(ShopsError::IllegalStatusTransition { from, to });
            }
            let mut saved = order.clone();
            saved.status = from;
            let at = Some(now());
            match to {
                Status::New => {
                    update!(saved { status: to }).await?;
                }
                Status::InProgress => {
                    update!(saved {
                        status: to,
                        in_progress_at: at
                    })
                    .await?;
                }
                Status::Paid => {
                    update!(saved {
                        status: to,
                        paid_at: at
                    })
                    .await?;
                }
                Status::Fulfilled => {
                    update!(saved {
                        status: to,
                        fulfilled_at: at
                    })
                    .await?;
                }
                Status::Canceled => {
                    update!(saved {
                        status: to,
                        canceled_at: at
                    })
                    .await?;
                }
                Status::Refunded => {
                    update!(saved {
                        status: to,
                        refunded_at: at
                    })
                    .await?;
                }
            }
            match (from, to) {
                (_, Status::Canceled) | (Status::Paid, Status::Refunded) => {
                    ReleaseStock::execute(&saved, false).await?;
                }
                (_, Status::Fulfilled) => {
                    ReleaseStock::execute(&saved, true).await?;
                }
                _ => {}
            }
            if to == Status::Canceled {
                // A canceled order was never paid: hand back any store credit applied to it.
                RestoreStoreCredit::new().execute(&saved).await?;
                saved = saved.reload().await?;
            }
            if to == Status::Refunded {
                // Store credit applied to the order is the buyer's money: it goes back on every
                // refund. Refunded is terminal and read under the row lock, so a retried refund
                // returns nothing twice. Both writes are the package's own: they commit with the
                // refund or not at all, so a failure leaves the order refundable again.
                let returned = RestoreStoreCredit::new().execute(&saved).await?;
                GrantStoreCreditOnRefund::new()
                    .execute(&saved, returned.as_ref())
                    .await?;
                saved = saved.reload().await?;
            }
            Ok((saved, from))
        }))
        .await?;
        fire(OrderStatusChanged {
            order: saved.clone(),
            from,
            to,
        })
        .await?;
        match to {
            Status::Paid => fire(OrderPaid { order: saved.clone() }).await?,
            Status::Fulfilled => fire(OrderFulfilled { order: saved.clone() }).await?,
            Status::Canceled => fire(OrderCanceled { order: saved.clone() }).await?,
            Status::Refunded => fire(OrderRefunded { order: saved.clone() }).await?,
            Status::New | Status::InProgress => {}
        }
        Ok(saved)
    }
}
