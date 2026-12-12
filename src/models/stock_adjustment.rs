use laravel::db::{Condition, col};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::StockReason;
use crate::error::ShopsError;
use crate::models::ProductVariant;

/// One row of the stock ledger: a signed quantity, its reason, an optional reference (the order,
/// a purchase order) and a note.
///
/// Soft-deleted like the PHP twin's; filter [`StockAdjustment::kept`] in your own queries.
#[model(morph = "stock_adjustment")]
pub struct StockAdjustment {
    /// The key.
    pub id: i64,
    /// The variant.
    pub product_variant_id: i64,
    /// The signed change.
    pub quantity: i64,
    /// Why the stock moved.
    pub reason: StockReason,
    /// The reference's morph name.
    pub reference_type: Option<String>,
    /// The reference's key ([`ReferenceKey`](crate::ReferenceKey)).
    pub reference_id: Option<crate::ReferenceKey>,
    /// A note (a PO number, an RMA).
    pub note: Option<String>,
    /// Created.
    pub created_at: Option<Timestamp>,
    /// Updated.
    pub updated_at: Option<Timestamp>,
    /// Soft-deleted.
    pub deleted_at: Option<Timestamp>,
    /// The parent row (a relation, for factories and eager loading).
    #[belongs_to(foreign_key = "product_variant_id")]
    #[serde(skip)]
    pub parent: BelongsTo<ProductVariant>,
}

impl StockAdjustment {
    /// Rows that aren't soft-deleted.
    #[must_use]
    pub fn kept() -> Condition {
        col("stock_adjustments.deleted_at").is_null()
    }

    /// The reference, when it has one.
    #[must_use]
    pub fn reference(&self) -> Option<ModelRef> {
        match (&self.reference_type, &self.reference_id) {
            (Some(kind), Some(id)) => Some(ModelRef::new(kind.clone(), crate::keys::reference_ref(id))),
            _ => None,
        }
    }

    /// The variant (trashed ones too: the ledger outlives them).
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn variant(&self) -> Result<Option<ProductVariant>, ShopsError> {
        Ok(ProductVariant::query()
            .filter(ProductVariant::id.eq(self.product_variant_id))
            .first()
            .await?)
    }
}

/// Soft deletes, as the PHP twin's `SoftDeletes`.
impl StockAdjustment {
    /// Soft-deletes the ledger row; the ledger row as saved.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn trash(&self) -> Result<Self, crate::error::ShopsError> {
        let mut saved = self.clone();
        laravel::model::update!(saved {
            deleted_at: Some(super::now())
        })
        .await?;
        Ok(saved)
    }

    /// Restores a soft-deleted ledger row; the ledger row as saved.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn restore(&self) -> Result<Self, crate::error::ShopsError> {
        let mut saved = self.clone();
        laravel::model::update!(saved { deleted_at: None }).await?;
        Ok(saved)
    }
}

/// Builds ledger rows: a delivery of 1–50 on a new variant.
#[factory(StockAdjustment)]
pub struct StockAdjustmentFactory;

impl StockAdjustmentFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<StockAdjustment> {
        create!(StockAdjustment {
            parent: ProductVariant::factory(),
            quantity: fake.number(1..=50),
            reason: StockReason::Received,
        })
    }
}
