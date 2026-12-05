use crate::actions::{AdjustStock, transaction};
use crate::enums::StockReason;
use crate::error::ShopsError;
use crate::models::Order;

/// Reserves each order line's quantity against its variant's stock, each hold checked under the
/// variant's row lock. One transaction: an oversell on any line rolls back every reservation.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ReserveStock;

impl ReserveStock {
    pub(crate) async fn execute(order: &Order) -> Result<(), ShopsError> {
        let reference = order.model_ref();
        transaction(async || {
            for item in order.items().await? {
                let Some(variant) = item.variant().await? else {
                    continue;
                };
                AdjustStock::new()
                    .execute(&variant, item.quantity, StockReason::Reserved, Some(&reference), None)
                    .await?;
            }
            Ok(())
        })
        .await
    }
}
