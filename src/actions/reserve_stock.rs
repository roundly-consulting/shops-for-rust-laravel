use crate::actions::{AdjustStock, lock_variants, transaction};
use crate::enums::StockReason;
use crate::error::ShopsError;
use crate::models::{Order, OrderItem};

/// Reserves each order line's quantity against its variant's stock, each hold checked under the
/// variant's row lock. One transaction: an oversell on any line rolls back every reservation.
/// The variants are locked in key order, never in line order, so two checkouts holding the same
/// variants in opposite order can't deadlock.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ReserveStock;

impl ReserveStock {
    pub(crate) async fn execute(order: &Order) -> Result<(), ShopsError> {
        let reference = order.model_ref();
        transaction(async || {
            let items = in_variant_order(order.items().await?);
            lock_variants(items.iter().filter_map(|item| item.product_variant_id)).await?;
            for item in items {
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

/// `items` sorted by variant key (lines without a variant last), the order every stock move
/// locks the variants in.
pub(crate) fn in_variant_order(mut items: Vec<OrderItem>) -> Vec<OrderItem> {
    items.sort_by_key(|item| (item.product_variant_id.is_none(), item.product_variant_id, item.id));
    items
}
