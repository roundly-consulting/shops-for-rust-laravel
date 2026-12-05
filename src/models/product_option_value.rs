use laravel::db::{Condition, col};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model, update};
use laravel::time::Timestamp;

use crate::error::ShopsError;
use crate::models::{ProductOption, ProductVariant, ProductVariantOptionValue, now};

/// One value of an option (S, M, Red).
///
/// Soft-deleted like the PHP twin's; filter [`ProductOptionValue::kept`] in your own queries.
#[model(morph = "product_option_value")]
pub struct ProductOptionValue {
    /// The key.
    pub id: i64,
    /// The option.
    pub product_option_id: i64,
    /// The value.
    pub value: String,
    /// The display order.
    #[default]
    pub position: i64,
    /// Created.
    pub created_at: Option<Timestamp>,
    /// Updated.
    pub updated_at: Option<Timestamp>,
    /// Soft-deleted.
    pub deleted_at: Option<Timestamp>,
    /// The parent row (a relation, for factories and eager loading).
    #[belongs_to(foreign_key = "product_option_id")]
    #[serde(skip)]
    pub parent: BelongsTo<ProductOption>,
}

impl ProductOptionValue {
    /// Rows that aren't soft-deleted.
    #[must_use]
    pub fn kept() -> Condition {
        col("product_option_values.deleted_at").is_null()
    }

    /// Soft-deleted rows only.
    #[must_use]
    pub fn only_trashed() -> Condition {
        col("product_option_values.deleted_at").is_not_null()
    }

    /// The (kept) option.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn option(&self) -> Result<Option<ProductOption>, ShopsError> {
        Ok(ProductOption::query()
            .filter(ProductOption::id.eq(self.product_option_id) & ProductOption::kept())
            .first()
            .await?)
    }

    /// The (kept) variants carrying the value, by id.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn variants(&self) -> Result<Vec<ProductVariant>, ShopsError> {
        let ids: Vec<i64> = ProductVariantOptionValue::query()
            .filter(ProductVariantOptionValue::product_option_value_id.eq(self.id))
            .get()
            .await?
            .into_iter()
            .map(|row| row.product_variant_id)
            .collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Ok(ProductVariant::query()
            .filter(ProductVariant::id.is_in(ids) & ProductVariant::kept())
            .order_by(ProductVariant::id.asc())
            .get()
            .await?)
    }

    /// Soft-deletes the value; the value as saved.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn trash(&self) -> Result<Self, ShopsError> {
        let mut saved = self.clone();
        update!(saved {
            deleted_at: Some(now())
        })
        .await?;
        Ok(saved)
    }

    /// Restores a soft-deleted value; the value as saved.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn restore(&self) -> Result<Self, ShopsError> {
        let mut saved = self.clone();
        update!(saved { deleted_at: None }).await?;
        Ok(saved)
    }
}

/// Builds option values: a word on a new option.
#[factory(ProductOptionValue)]
pub struct ProductOptionValueFactory;

impl ProductOptionValueFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<ProductOptionValue> {
        create!(ProductOptionValue {
            parent: ProductOption::factory(),
            value: fake.word(),
            position: 0,
        })
    }
}
