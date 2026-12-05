use laravel::model::update;

use crate::actions::{ReleaseStock, RestoreStoreCredit, lock_order, transaction};
use crate::enums::Status;
use crate::error::ShopsError;
use crate::events::{OrderCanceled, OrderFulfilled, OrderPaid, OrderRefunded, OrderStatusChanged};
use crate::models::{Order, now};

/// Moves an order to a new status: checks the transition map against the status read under the
/// order's row lock (so two requests never both make the same move), stamps the status's
/// timestamp, settles stock (cancel and a paid-but-unfulfilled refund release it, fulfil sells
/// it), hands applied store credit back on cancel, and fires [`OrderStatusChanged`] plus the
/// status's own event once it commits. A move that fails changes nothing.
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
            Ok((saved, from))
        }))
        .await?;
        OrderStatusChanged {
            order: saved.clone(),
            from,
            to,
        }
        .dispatch()
        .await?;
        match to {
            Status::Paid => OrderPaid { order: saved.clone() }.dispatch().await?,
            Status::Fulfilled => OrderFulfilled { order: saved.clone() }.dispatch().await?,
            Status::Canceled => OrderCanceled { order: saved.clone() }.dispatch().await?,
            Status::Refunded => OrderRefunded { order: saved.clone() }.dispatch().await?,
            Status::New | Status::InProgress => {}
        }
        Ok(saved)
    }
}
