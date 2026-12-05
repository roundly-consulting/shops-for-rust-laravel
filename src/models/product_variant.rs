use laravel::db::{Condition, col};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model, update};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use media_library_for_rust_laravel::{HasMedia, Media, MediaBuckets};
use money_for_rust_laravel::{Money, MoneyColumns};
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

use crate::config::ShopsConfig;
use crate::error::ShopsError;
use crate::media;
use crate::models::{Product, ProductOptionValue, ProductVariantOptionValue, now};

/// A sellable unit of a product: a SKU (unique within the product), an optional name, a money
/// price, a tax class, and stock (`stock` on hand, `reserved` for placed orders) when tracked.
///
/// Stock moves only through the ledger ([`shops().inventory(..)`](crate::InventoryHandle) and
/// checkout); never write `stock` or `reserved` yourself. Soft-deleted like the PHP twin's; filter
/// [`ProductVariant::kept`] in your own queries.
#[model(morph = "product_variant")]
pub struct ProductVariant {
    /// The key.
    pub id: i64,
    /// The product.
    pub product_id: i64,
    /// The SKU.
    pub sku: String,
    /// The name (none: the product's).
    pub name: Option<String>,
    /// The price in minor units (with [`currency`](Self::currency)); read it with
    /// [`price`](Self::price).
    #[column("price")]
    #[serde(rename = "price")]
    pub price_minor: Decimal,
    /// The price's currency code.
    pub currency: String,
    /// The tax class.
    #[default]
    pub tax_class: String,
    /// Whether stock is tracked (an untracked variant is always in stock).
    #[default]
    pub track_stock: bool,
    /// On-hand stock.
    #[default]
    pub stock: i64,
    /// Held for placed orders.
    #[default]
    pub reserved: i64,
    /// The display order (the lowest is the product's default variant).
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

impl HasMedia for ProductVariant {
    fn register_media_buckets_with(buckets: &mut MediaBuckets, config: &laravel::config::Config) {
        let settings = media::settings(config);
        buckets.add(media::catalog_bucket(&settings.variant_bucket, &settings));
    }
}

impl ProductVariant {
    /// Creates a variant of `product` priced `price` (the default variant's shape).
    pub(crate) async fn create_for(
        product: i64,
        sku: String,
        name: Option<String>,
        price: &Money,
    ) -> Result<Self, ShopsError> {
        let (price_minor, currency) = MoneyColumns::write("price", price)?;
        Ok(create!(ProductVariant {
            product_id: product,
            sku,
            name,
            price_minor,
            currency,
        })
        .await?)
    }

    /// Rows that aren't soft-deleted.
    #[must_use]
    pub fn kept() -> Condition {
        col("product_variants.deleted_at").is_null()
    }

    /// Soft-deleted rows only.
    #[must_use]
    pub fn only_trashed() -> Condition {
        col("product_variants.deleted_at").is_not_null()
    }

    /// Variants that can sell `quantity` now: untracked, or with that much available.
    #[must_use]
    pub fn in_stock_condition(quantity: i64) -> Condition {
        let available: Condition = laravel::db::raw!("stock - reserved >= {quantity}").into();
        Self::track_stock.eq(false) | available
    }

    /// Whether it is soft-deleted.
    #[must_use]
    pub fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// The price.
    ///
    /// # Errors
    ///
    /// A stored amount in a currency the money library doesn't know.
    pub fn price(&self) -> Result<Money, ShopsError> {
        crate::support::money("price", &self.price_minor, &self.currency)
    }

    /// Reprices the variant (its currency follows the money); the variant as saved. Lines
    /// already in carts and orders keep the price they snapshotted.
    ///
    /// # Errors
    ///
    /// A price the money columns refuse, or a database error.
    pub async fn set_price(&self, price: &Money) -> Result<Self, ShopsError> {
        let (price_minor, currency) = MoneyColumns::write("price", price)?;
        let mut saved = self.clone();
        update!(saved { price_minor, currency }).await?;
        Ok(saved)
    }

    /// On-hand stock minus what placed orders hold.
    #[must_use]
    pub const fn available_stock(&self) -> i64 {
        self.stock - self.reserved
    }

    /// Whether `quantity` can be sold now (always for an untracked variant).
    #[must_use]
    pub const fn in_stock(&self, quantity: i64) -> bool {
        !self.track_stock || self.available_stock() >= quantity
    }

    /// The variant as a host-facing reference.
    #[must_use]
    pub fn model_ref(&self) -> ModelRef {
        ModelRef::new(<Self as laravel::model::Model>::META.morph, RefKey::Int(self.id))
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

    /// The name lines snapshot: the variant's own, else its product's (in the current locale),
    /// else `""`.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn display_name(&self) -> Result<String, ShopsError> {
        if let Some(name) = &self.name {
            return Ok(name.clone());
        }
        let product = Product::query().filter(Product::id.eq(self.product_id)).first().await?;
        Ok(product.and_then(|product| product.localized_name()).unwrap_or_default())
    }

    /// The (kept) option values the variant carries, by id.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn option_values(&self) -> Result<Vec<ProductOptionValue>, ShopsError> {
        let ids: Vec<i64> = ProductVariantOptionValue::query()
            .filter(ProductVariantOptionValue::product_variant_id.eq(self.id))
            .get()
            .await?
            .into_iter()
            .map(|row| row.product_option_value_id)
            .collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Ok(ProductOptionValue::query()
            .filter(ProductOptionValue::id.is_in(ids) & ProductOptionValue::kept())
            .order_by(ProductOptionValue::id.asc())
            .get()
            .await?)
    }

    /// Gives the variant the option values `values` (the PHP `optionValues()->attach()`).
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn attach_option_values(&self, values: &[i64]) -> Result<(), ShopsError> {
        ProductVariantOptionValue::attach(self.id, values).await
    }

    /// Takes the option values `values` off the variant.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn detach_option_values(&self, values: &[i64]) -> Result<(), ShopsError> {
        ProductVariantOptionValue::detach(self.id, values).await
    }

    /// The variant's images, in order.
    ///
    /// # Errors
    ///
    /// A media-library error.
    pub async fn variant_images(&self) -> Result<Vec<Media>, ShopsError> {
        Ok(self.get_media(&ShopsConfig::current().variant_bucket).await?)
    }

    /// The first image's URL (`variant` when generated, else the original); the bucket's fallback
    /// URL, else `""`, without one.
    ///
    /// # Errors
    ///
    /// A media-library error.
    pub async fn variant_image_url(&self, variant: &str) -> Result<String, ShopsError> {
        let bucket = ShopsConfig::current().variant_bucket;
        let image = self.get_media(&bucket).await?.into_iter().next();
        media::url(self.media_owner(), &bucket, image.as_ref(), variant).await
    }

    /// Every image's URL (`variant` where generated, else the originals).
    ///
    /// # Errors
    ///
    /// A media-library error.
    pub async fn variant_image_urls(&self, variant: &str) -> Result<Vec<String>, ShopsError> {
        let bucket = ShopsConfig::current().variant_bucket;
        let mut urls = Vec::new();
        for image in self.get_media(&bucket).await? {
            urls.push(media::url(self.media_owner(), &bucket, Some(&image), variant).await?);
        }
        Ok(urls)
    }

    /// The variant as stored now.
    ///
    /// # Errors
    ///
    /// A database error, or [`ShopsError::NotFound`] when the row is gone.
    pub async fn reload(&self) -> Result<Self, ShopsError> {
        Self::query()
            .filter(Self::id.eq(self.id))
            .first()
            .await?
            .ok_or(ShopsError::NotFound {
                model: "product_variant",
                key: self.id,
            })
    }

    /// Soft-deletes the variant; the variant as saved.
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

    /// Restores a soft-deleted variant; the variant as saved.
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

/// Builds variants: a SKU, a two-word name, a EUR or USD price and some stock, on a new product;
/// states [`with_eur_price`](Self::with_eur_price), [`untracked`](Self::untracked) and
/// [`with_stock`](Self::with_stock).
#[factory(ProductVariant)]
pub struct ProductVariantFactory;

impl ProductVariantFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<ProductVariant> {
        let currency = if fake.boolean(50) { "EUR" } else { "USD" };
        let sku = format!("SKU-{}-{}", fake.number(1000..=9999), fake.number(100..=999));
        create!(ProductVariant {
            parent: Product::factory(),
            sku,
            name: Some(fake.words(2)),
            price_minor: Decimal::from(fake.number(100..=5000)),
            currency: currency.to_owned(),
            tax_class: "standard".to_owned(),
            track_stock: true,
            stock: fake.number(0..=100),
            reserved: 0,
            position: 0,
        })
    }

    /// Priced `minor` cents in EUR.
    #[must_use]
    pub fn with_eur_price(self, minor: i64) -> Self {
        self.state(move |variant, _| variant.currency("EUR").price_minor(Decimal::from(minor)))
    }

    /// Stock not tracked.
    #[must_use]
    pub fn untracked(self) -> Self {
        self.state(|variant, _| variant.track_stock(false))
    }

    /// With `stock` on hand.
    #[must_use]
    pub fn with_stock(self, stock: i64) -> Self {
        self.state(move |variant, _| variant.stock(stock))
    }
}
