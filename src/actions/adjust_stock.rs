use laravel::model::{create, update};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::transaction;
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
/// `SHOPS_LOW_STOCK_THRESHOLD` to at or below it.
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
    /// [`ShopsError::InvalidQuantity`] for a zero delta or one against the reason's sign,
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
        let reference = reference.map(crate::support::morph).transpose()?;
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
                let reserved = locked.reserved.saturating_add(delta).max(0);
                update!(locked { reserved }).await?;
            } else {
                if locked.track_stock && delta < 0 && available_before.saturating_add(delta) < 0 {
                    return Err(insufficient(&locked, delta.saturating_abs()));
                }
                let stock = locked.stock.saturating_add(delta);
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
            StockAdjusted {
                variant: locked.clone(),
                adjustment: adjustment.clone(),
            }
            .dispatch()
            .await?;
            if locked.track_stock {
                let threshold = ShopsConfig::current().low_stock_threshold();
                if available_before > threshold && locked.available_stock() <= threshold {
                    StockRanLow {
                        variant: locked.clone(),
                        threshold,
                    }
                    .dispatch()
                    .await?;
                }
            }
            Ok(adjustment)
        })
        .await
    }
}

fn insufficient(variant: &ProductVariant, requested: i64) -> ShopsError {
    ShopsError::InsufficientStock {
        sku: variant.sku.clone(),
        requested,
        available: variant.available_stock(),
    }
}
