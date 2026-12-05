use laravel::db::{Condition, col};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model, update};
use laravel::time::Timestamp;

use crate::error::ShopsError;
use crate::models::{Product, ProductOptionValue, now};

/// A purchasable axis of a product (Size, Colour), with ordered values.
///
/// Soft-deleted like the PHP twin's; filter [`ProductOption::kept`] in your own queries.
#[model(morph = "product_option")]
pub struct ProductOption {
    /// The key.
    pub id: i64,
    /// The product.
    pub product_id: i64,
    /// The name.
    pub name: String,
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
    #[belongs_to(foreign_key = "product_id")]
    #[serde(skip)]
    pub parent: BelongsTo<Product>,
}

impl ProductOption {
    /// Rows that aren't soft-deleted.
    #[must_use]
    pub fn kept() -> Condition {
        col("product_options.deleted_at").is_null()
    }

    /// Soft-deleted rows only.
    #[must_use]
    pub fn only_trashed() -> Condition {
        col("product_options.deleted_at").is_not_null()
    }

    /// The (kept) product.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn product(&self) -> Result<Option<Product>, ShopsError> {
        Ok(Product::query()
            .filter(Product::id.eq(self.product_id) & Product::kept())
            .first()
            .await?)
    }

    /// The (kept) values, by position.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn values(&self) -> Result<Vec<ProductOptionValue>, ShopsError> {
        Ok(ProductOptionValue::query()
            .filter(ProductOptionValue::product_option_id.eq(self.id) & ProductOptionValue::kept())
            .order_by(ProductOptionValue::position.asc())
            .order_by(ProductOptionValue::id.asc())
            .get()
            .await?)
    }

    /// Adds a value at `position`.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn add_value(&self, value: &str, position: i64) -> Result<ProductOptionValue, ShopsError> {
        Ok(create!(ProductOptionValue {
            product_option_id: self.id,
            value: value.to_owned(),
            position,
        })
        .await?)
    }

    /// Soft-deletes the option; the option as saved.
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

    /// Restores a soft-deleted option; the option as saved.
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

/// Builds options: Size, Colour or Material on a new product.
#[factory(ProductOption)]
pub struct ProductOptionFactory;

impl ProductOptionFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<ProductOption> {
        let names = ["Size", "Colour", "Material"];
        let name = names[usize::try_from(fake.number(0..=2)).unwrap_or(0)].to_owned();
        create!(ProductOption {
            parent: Product::factory(),
            name,
            position: 0,
        })
    }
}
