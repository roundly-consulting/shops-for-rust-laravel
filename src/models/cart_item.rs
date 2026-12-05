use laravel::db::{Condition, col};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use money_for_rust_laravel::Money;

use crate::error::ShopsError;
use crate::models::{Cart, ProductVariant};

/// A cart line: the variant and the snapshot taken when it was added (name, SKU, price, tax
/// class), so a later catalog change never re-prices the cart.
///
/// Soft-deleted like the PHP twin's; filter [`CartItem::kept`] in your own queries.
#[model(morph = "cart_item")]
pub struct CartItem {
    /// The key.
    pub id: i64,
    /// The cart.
    pub cart_id: i64,
    /// The variant (none once it was deleted for good).
    pub product_variant_id: Option<i64>,
    /// The name snapshot.
    pub name: String,
    /// The SKU snapshot.
    pub sku: Option<String>,
    /// How many (1..=32767).
    #[default]
    pub quantity: i64,
    /// The unit price snapshot in minor units; read it with [`price`](Self::price).
    #[column("price")]
    #[serde(rename = "price")]
    pub price_minor: Decimal,
    /// The price's currency code.
    pub currency: String,
    /// The tax class snapshot.
    #[default]
    pub tax_class: String,
    /// Created.
    pub created_at: Option<Timestamp>,
    /// Updated.
    pub updated_at: Option<Timestamp>,
    /// Soft-deleted.
    pub deleted_at: Option<Timestamp>,
    /// The parent row (a relation, for factories and eager loading).
    #[belongs_to(foreign_key = "cart_id")]
    #[serde(skip)]
    pub parent: BelongsTo<Cart>,
}

impl CartItem {
    /// Rows that aren't soft-deleted.
    #[must_use]
    pub fn kept() -> Condition {
        col("cart_items.deleted_at").is_null()
    }

    /// The unit price.
    ///
    /// # Errors
    ///
    /// A stored amount in a currency the money library doesn't know.
    pub fn price(&self) -> Result<Money, ShopsError> {
        crate::support::money("price", &self.price_minor, &self.currency)
    }

    /// The (kept) variant, if any.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn variant(&self) -> Result<Option<ProductVariant>, ShopsError> {
        match self.product_variant_id {
            Some(id) => Ok(ProductVariant::query()
                .filter(ProductVariant::id.eq(id) & ProductVariant::kept())
                .first()
                .await?),
            None => Ok(None),
        }
    }

    /// The (kept) cart.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn cart(&self) -> Result<Option<Cart>, ShopsError> {
        Ok(Cart::query()
            .filter(Cart::id.eq(self.cart_id) & Cart::kept())
            .first()
            .await?)
    }
}

/// Soft deletes, as the PHP twin's `SoftDeletes`.
impl CartItem {
    /// Soft-deletes the cart line; the cart line as saved.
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

    /// Restores a soft-deleted cart line; the cart line as saved.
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

/// Builds cart lines: a two-word name, a SKU, 1–5 at a EUR price, on a new cart.
#[factory(CartItem)]
pub struct CartItemFactory;

impl CartItemFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<CartItem> {
        create!(CartItem {
            parent: Cart::factory(),
            name: fake.words(2),
            sku: Some(format!("SKU-{}", fake.number(1000..=9999))),
            quantity: fake.number(1..=5),
            price_minor: Decimal::from(fake.number(100..=5000)),
            currency: "EUR".to_owned(),
            tax_class: "standard".to_owned(),
        })
    }
}
