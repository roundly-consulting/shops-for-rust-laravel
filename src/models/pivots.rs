use laravel::model::{create, model};
use laravel::time::Timestamp;

use crate::error::ShopsError;

/// A join row: a product is filed under a category (`category_product`, with timestamps).
#[model(table = "category_product", morph = "category_product")]
pub struct CategoryProduct {
    /// The key.
    pub id: i64,
    /// The product.
    pub product_id: i64,
    /// The category.
    pub category_id: i64,
    /// Created.
    pub created_at: Option<Timestamp>,
    /// Updated.
    pub updated_at: Option<Timestamp>,
}

impl CategoryProduct {
    pub(crate) async fn attach(product_id: i64, categories: &[i64]) -> Result<(), ShopsError> {
        for &category_id in categories {
            let exists = Self::query()
                .filter(Self::product_id.eq(product_id) & Self::category_id.eq(category_id))
                .exists()
                .await?;
            if !exists {
                create!(Self {
                    product_id,
                    category_id
                })
                .await?;
            }
        }
        Ok(())
    }

    pub(crate) async fn detach(product_id: i64, categories: &[i64]) -> Result<(), ShopsError> {
        if categories.is_empty() {
            return Ok(());
        }
        Self::query()
            .filter(Self::product_id.eq(product_id) & Self::category_id.is_in(categories.to_vec()))
            .delete()
            .await?;
        Ok(())
    }

    pub(crate) async fn sync(product_id: i64, categories: &[i64]) -> Result<(), ShopsError> {
        let current: Vec<i64> = Self::query()
            .filter(Self::product_id.eq(product_id))
            .get()
            .await?
            .into_iter()
            .map(|row| row.category_id)
            .collect();
        let gone: Vec<i64> = current.iter().copied().filter(|id| !categories.contains(id)).collect();
        Self::detach(product_id, &gone).await?;
        Self::attach(product_id, categories).await
    }
}

/// A join row: a variant carries an option value (`product_variant_option_value`).
#[model(table = "product_variant_option_value", morph = "product_variant_option_value")]
pub struct ProductVariantOptionValue {
    /// The key.
    pub id: i64,
    /// The variant.
    pub product_variant_id: i64,
    /// The option value.
    pub product_option_value_id: i64,
    /// Created.
    pub created_at: Option<Timestamp>,
    /// Updated.
    pub updated_at: Option<Timestamp>,
}

impl ProductVariantOptionValue {
    pub(crate) async fn attach(variant_id: i64, values: &[i64]) -> Result<(), ShopsError> {
        for &value_id in values {
            let exists = Self::query()
                .filter(Self::product_variant_id.eq(variant_id) & Self::product_option_value_id.eq(value_id))
                .exists()
                .await?;
            if !exists {
                create!(Self {
                    product_variant_id: variant_id,
                    product_option_value_id: value_id,
                })
                .await?;
            }
        }
        Ok(())
    }

    pub(crate) async fn detach(variant_id: i64, values: &[i64]) -> Result<(), ShopsError> {
        if values.is_empty() {
            return Ok(());
        }
        Self::query()
            .filter(Self::product_variant_id.eq(variant_id) & Self::product_option_value_id.is_in(values.to_vec()))
            .delete()
            .await?;
        Ok(())
    }
}
