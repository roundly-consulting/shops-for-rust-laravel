use laravel::model::{create, update};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::{fire, transaction};
use crate::config::ShopsConfig;
use crate::enums::StockReason;
use crate::error::ShopsError;
use crate::events::{StockAdjusted, StockRanLow};
use crate::models::{ProductVariant, StockAdjustment};

/// Applies a signed stock delta to a variant under its row lock, writing an auditable ledger
/// row. The sign must match the reason (received / returned / reserved add, sold / released
/// remove, manual either way) and a zero delta is refused, before anything is written. A sale or
/// a reservation that would take a tracked variant's available stock below zero is refused,
/// decided against the locked row, never the caller's copy; untracked variants only record the
/// ledger row. [`StockRanLow`] fires when an adjustment takes available stock from above
/// `SHOPS_LOW_STOCK_THRESHOLD` to at or below it. Both events fire once the move commits; a
/// failing listener is reported, never returned (the move happened, and a retry would book it
/// twice). The delta and the resulting stock must fit the 32-bit stock columns.
#[derive(Clone, Copy, Debug, Default)]
pub struct AdjustStock;

impl AdjustStock {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Moves `variant`'s stock by `delta` for `reason`, pointing the ledger row at `reference`
    /// (a purchase order, an RMA, the order a return came from); the ledger row.
    ///
    /// # Errors
    ///
    /// [`ShopsError::InvalidQuantity`] for a zero delta, one against the reason's sign, or one that
    /// would take the delta or the stock past the 32-bit columns,
    /// [`ShopsError::InsufficientStock`] when a tracked variant can't cover it,
    /// [`ShopsError::NotFound`] for a deleted variant, [`ShopsError::UnsupportedKey`] for a
    /// reference without an integer key.
    pub async fn execute(
        &self,
        variant: &ProductVariant,
        delta: i64,
        reason: StockReason,
        reference: Option<&ModelRef>,
        note: Option<&str>,
    ) -> Result<StockAdjustment, ShopsError> {
        if delta == 0 {
            return Err(ShopsError::zero_delta(reason));
        }
        let direction = reason.direction();
        if direction != 0 && delta.signum() != direction {
            return Err(ShopsError::wrong_sign(reason, delta));
        }
        if i32::try_from(delta).is_err() {
            // The ledger's `quantity` (and the stock columns) are 32-bit integers.
            return Err(ShopsError::delta_out_of_range(delta));
        }
        let reference = reference.map(crate::support::reference).transpose()?;
        transaction(async || {
            let mut locked = ProductVariant::query()
                .filter(ProductVariant::id.eq(variant.id) & ProductVariant::kept())
                .lock_for_update()
                .first()
                .await?
                .ok_or(ShopsError::NotFound {
                    model: "product_variant",
                    key: variant.id,
                })?;
            let available_before = locked.available_stock();
            if reason.affects_reserved() {
                // A hold is taken against what is available on the locked row, so two checkouts
                // can never both reserve the last unit.
                if locked.track_stock && delta > 0 && available_before < delta {
                    return Err(insufficient(&locked, delta));
                }
                let reserved = within_column("Reserved stock", &locked.sku, locked.reserved, delta)?.max(0);
                update!(locked { reserved }).await?;
            } else {
                if locked.track_stock && delta < 0 && available_before.saturating_add(delta) < 0 {
                    return Err(insufficient(&locked, delta.saturating_abs()));
                }
                let stock = within_column("Stock", &locked.sku, locked.stock, delta)?;
                update!(locked { stock }).await?;
            }
            let (reference_type, reference_id) = reference.clone().unzip();
            let adjustment = create!(StockAdjustment {
                product_variant_id: locked.id,
                quantity: delta,
                reason,
                reference_type,
                reference_id,
                note: note.map(str::to_owned),
            })
            .await?;
            fire(StockAdjusted {
                variant: locked.clone(),
                adjustment: adjustment.clone(),
            })
            .await?;
            if locked.track_stock {
                let threshold = ShopsConfig::current().low_stock_threshold();
                if available_before > threshold && locked.available_stock() <= threshold {
                    fire(StockRanLow {
                        variant: locked.clone(),
                        threshold,
                    })
                    .await?;
                }
            }
            Ok(adjustment)
        })
        .await
    }
}

/// `current + delta` when it fits the 32-bit stock columns.
fn within_column(what: &str, sku: &str, current: i64, delta: i64) -> Result<i64, ShopsError> {
    let value = i128::from(current) + i128::from(delta);
    i32::try_from(value)
        .map(i64::from)
        .map_err(|_| ShopsError::stock_out_of_range(what, sku, value))
}

fn insufficient(variant: &ProductVariant, requested: i64) -> ShopsError {
    ShopsError::InsufficientStock {
        sku: variant.sku.clone(),
        requested,
        available: variant.available_stock(),
    }
}
