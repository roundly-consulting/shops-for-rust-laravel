use crate::actions::{AdjustStock, transaction};
use crate::enums::StockReason;
use crate::error::ShopsError;
use crate::models::Order;

/// Releases the stock reserved for an order: canceling hands it back to availability
/// (`sell: false`), fulfilling turns the reservation into a sale (`sell: true`, on-hand stock
/// goes down).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ReleaseStock;

impl ReleaseStock {
    pub(crate) async fn execute(order: &Order, sell: bool) -> Result<(), ShopsError> {
        let reference = order.model_ref();
        transaction(async || {
            for item in order.items().await? {
                let Some(variant) = item.variant().await? else {
                    continue;
                };
                AdjustStock::new()
                    .execute(&variant, -item.quantity, StockReason::Released, Some(&reference), None)
                    .await?;
                if sell {
                    AdjustStock::new()
                        .execute(&variant, -item.quantity, StockReason::Sold, Some(&reference), None)
                        .await?;
                }
            }
            Ok(())
        })
        .await
    }
}
