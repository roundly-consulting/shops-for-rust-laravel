use attributes_for_rust_laravel::{AttributeDefinition, HasAttributes};
use laravel::db::{Condition, col};
use laravel::model::{Changes, Draft, Faker, Hooks, IntoCreate, create, factory, model, update};
use laravel::time::{SignedDuration, Timestamp};
use media_library_for_rust_laravel::{HasMedia, Media, MediaBuckets};
use money_for_rust_laravel::{Currency, Money};
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use reviews_for_rust_laravel::{HasReviews, PendingReview};
use sluggable_for_rust_laravel::{ModelSlugs, SlugDefinition, SlugOptions, Sluggable};

use crate::config::ShopsConfig;
use crate::error::{ShopsError, framework};
use crate::media;
use crate::models::{
    Category, CategoryProduct, ProductOption, ProductVariant, ProductVariantFactory, Shop, now, translate,
};
use crate::translations::Translations;

/// A catalog product: a translatable name and description, one slug per locale unique within its
/// shop (the route key), publishing, categories, options and variants (the sellable units; a
/// product gets a default one when it is created), catalog media, reviews and spec-sheet
/// attributes.
///
/// Soft-deleted like the PHP twin's; Laravel Rust has no global scopes, so filter
/// [`Product::kept`] in your own queries. The relations below return kept rows only.
#[model(morph = "product", hooks)]
#[derive(PartialEq)]
pub struct Product {
    /// The key.
    pub id: i64,
    /// The owning shop (filled from [`CurrentShop`](crate::CurrentShop) when not given).
    pub shop_id: Option<i64>,
    /// The name per locale.
    pub name: Translations,
    /// The slug per locale (generated from the name, unique within the shop).
    #[default]
    pub slug: Translations,
    /// The description per locale.
    pub description: Option<Translations>,
    /// When it goes (or went) live; none: unpublished.
    pub published_at: Option<Timestamp>,
    /// Created.
    pub created_at: Option<Timestamp>,
    /// Updated.
    pub updated_at: Option<Timestamp>,
    /// Soft-deleted.
    pub deleted_at: Option<Timestamp>,
}

/// Soft-deleted (PHP `SoftDeletes`): the sluggable, attributes and reviews crates hide a trashed
/// row where PHP's scope would.
impl package_toolkit_for_rust_laravel::database::SoftDeletable for Product {
    const DELETED_AT: Option<&'static str> = Some("deleted_at");
}

impl Sluggable for Product {
    fn slug_options() -> SlugOptions<Self> {
        let config = ShopsConfig::current();
        SlugOptions::new([SlugDefinition::new(Self::slug)
            .from(Self::name)
            .unique_within(Self::shop_id)
            .soft_deletes(Self::deleted_at)
            .fallback_locale(Some(&config.fallback_locale()))
            .keep_history(config.slug_history)
            .route_key(true)])
    }
}

impl Hooks for Product {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        // The shop first: the per-shop slug uniqueness probe reads it.
        if draft.get(Self::shop_id).copied().flatten().is_none()
            && let Some(id) = crate::CurrentShop::id().await
        {
            draft.set(Self::shop_id, Some(id));
        }
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

impl HasMedia for Product {
    fn register_media_buckets_with(buckets: &mut MediaBuckets, config: &laravel::config::Config) {
        let settings = media::settings(config);
        buckets.add(media::catalog_bucket(&settings.featured_bucket, &settings).single_file());
        buckets.add(media::catalog_bucket(&settings.gallery_bucket, &settings));
    }
}

impl HasReviews for Product {}

impl HasAttributes for Product {
    fn attribute_definitions() -> Vec<AttributeDefinition> {
        ShopsConfig::current().product_attributes
    }
}

impl Product {
    /// Rows that aren't soft-deleted.
    #[must_use]
    pub fn kept() -> Condition {
        col("products.deleted_at").is_null()
    }

    /// Soft-deleted rows only.
    #[must_use]
    pub fn only_trashed() -> Condition {
        col("products.deleted_at").is_not_null()
    }

    /// Published by now.
    #[must_use]
    pub fn published() -> Condition {
        Self::published_at.is_not_null() & Self::published_at.le(Some(now()))
    }

    /// Not published, or publishing later.
    #[must_use]
    pub fn unpublished() -> Condition {
        Self::published_at.is_null() | Self::published_at.gt(Some(now()))
    }

    /// Owned by the shop with key `shop`.
    #[must_use]
    pub fn for_shop(shop: i64) -> Condition {
        Self::shop_id.eq(Some(shop))
    }

    /// Whether it is published by now.
    #[must_use]
    pub fn is_published(&self) -> bool {
        self.published_at.is_some_and(|at| at <= now())
    }

    /// Whether it is soft-deleted.
    #[must_use]
    pub fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// The (kept) product of `shop` whose slug is `slug`: in `locale`, or through the locale chain
    /// for none. The PHP scoped route binding of `/shops/{shop}/products/{product}`.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn find_by_slug(shop: Option<i64>, slug: &str, locale: Option<&str>) -> Result<Option<Self>, ShopsError> {
        let condition = ModelSlugs::<Self>::new().where_slug(slug, None, locale).await?;
        let scope = shop.map_or_else(|| Self::shop_id.is_null(), Self::for_shop);
        Ok(Self::query()
            .filter(Self::kept() & scope & condition)
            .order_by(Self::id.asc())
            .first()
            .await?)
    }

    /// The name in the current locale (with the configured fallback).
    #[must_use]
    pub fn localized_name(&self) -> Option<String> {
        translate(&self.name, None)
    }

    /// The name in `locale` (with the configured fallback).
    #[must_use]
    pub fn name_in(&self, locale: &str) -> Option<String> {
        translate(&self.name, Some(locale))
    }

    /// The slug in the current locale (with the configured fallback).
    #[must_use]
    pub fn localized_slug(&self) -> Option<String> {
        translate(&self.slug, None)
    }

    /// The slug in `locale` (with the configured fallback).
    #[must_use]
    pub fn slug_in(&self, locale: &str) -> Option<String> {
        translate(&self.slug, Some(locale))
    }

    /// The description in the current locale (with the configured fallback).
    #[must_use]
    pub fn localized_description(&self) -> Option<String> {
        translate(self.description.as_ref()?, None)
    }

    /// The description in `locale` (with the configured fallback).
    #[must_use]
    pub fn description_in(&self, locale: &str) -> Option<String> {
        translate(self.description.as_ref()?, Some(locale))
    }

    /// The product as a host-facing reference.
    #[must_use]
    pub fn model_ref(&self) -> ModelRef {
        ModelRef::new(<Self as laravel::model::Model>::META.morph, RefKey::Int(self.id))
    }

    /// The (kept) shop, if any.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn shop(&self) -> Result<Option<Shop>, ShopsError> {
        shop_of(self.shop_id).await
    }

    /// The (kept) variants, by position then id.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn variants(&self) -> Result<Vec<ProductVariant>, ShopsError> {
        Ok(ProductVariant::query()
            .filter(ProductVariant::product_id.eq(self.id) & ProductVariant::kept())
            .order_by(ProductVariant::position.asc())
            .order_by(ProductVariant::id.asc())
            .get()
            .await?)
    }

    /// The lowest-position (kept) variant: the product's default sellable unit.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn default_variant(&self) -> Result<Option<ProductVariant>, ShopsError> {
        Ok(ProductVariant::query()
            .filter(ProductVariant::product_id.eq(self.id) & ProductVariant::kept())
            .order_by(ProductVariant::position.asc())
            .order_by(ProductVariant::id.asc())
            .first()
            .await?)
    }

    /// The variant carrying exactly the option values `option_value_ids` (order and duplicates
    /// don't matter).
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn variant_for(&self, option_value_ids: &[i64]) -> Result<Option<ProductVariant>, ShopsError> {
        let mut wanted = option_value_ids.to_vec();
        wanted.sort_unstable();
        wanted.dedup();
        for variant in self.variants_by_id().await? {
            let mut ids: Vec<i64> = variant.option_values().await?.iter().map(|value| value.id).collect();
            ids.sort_unstable();
            if ids == wanted {
                return Ok(Some(variant));
            }
        }
        Ok(None)
    }

    async fn variants_by_id(&self) -> Result<Vec<ProductVariant>, ShopsError> {
        Ok(ProductVariant::query()
            .filter(ProductVariant::product_id.eq(self.id) & ProductVariant::kept())
            .order_by(ProductVariant::id.asc())
            .get()
            .await?)
    }

    /// The default variant's price; zero in the product's currency without a variant.
    ///
    /// # Errors
    ///
    /// A database error, or a stored price the money library refuses.
    pub async fn price(&self) -> Result<Money, ShopsError> {
        match self.default_variant().await? {
            Some(variant) => variant.price(),
            None => Ok(Money::zero(self.catalog_currency().await?)?),
        }
    }

    /// The currency the product is sold in: its (kept) shop's, else the package default.
    ///
    /// # Errors
    ///
    /// A database error, or an unknown currency code.
    pub async fn catalog_currency(&self) -> Result<Currency, ShopsError> {
        match self.shop().await? {
            Some(shop) => shop.money_currency(),
            None => Ok(Currency::of(&ShopsConfig::current().default_currency())?),
        }
    }

    /// The default variant's SKU: the fallback-locale slug upper-cased, with `-DEFAULT`, so the
    /// same product gets the same SKU whatever locale created it.
    #[must_use]
    pub fn default_variant_sku(&self) -> String {
        let fallback = ShopsConfig::current().fallback_locale();
        let slug = self
            .slug
            .get(&fallback)
            .map(str::to_owned)
            .or_else(|| self.localized_slug())
            .unwrap_or_else(|| self.id.to_string());
        format!("{slug}-DEFAULT").to_uppercase()
    }

    /// Creates the default variant (zero-priced in the product's currency) unless the product
    /// has a variant already; the PHP `created` listener runs it.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn ensure_default_variant(&self) -> Result<(), ShopsError> {
        let exists = ProductVariant::query()
            .filter(ProductVariant::product_id.eq(self.id) & ProductVariant::kept())
            .exists()
            .await?;
        if exists {
            return Ok(());
        }
        let price = Money::zero(self.catalog_currency().await?)?;
        ProductVariant::create_for(self.id, self.default_variant_sku(), None, &price).await?;
        Ok(())
    }

    /// The (kept) options, by position.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn options(&self) -> Result<Vec<ProductOption>, ShopsError> {
        Ok(ProductOption::query()
            .filter(ProductOption::product_id.eq(self.id) & ProductOption::kept())
            .order_by(ProductOption::position.asc())
            .order_by(ProductOption::id.asc())
            .get()
            .await?)
    }

    /// The (kept) categories, by id.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn categories(&self) -> Result<Vec<Category>, ShopsError> {
        let ids: Vec<i64> = CategoryProduct::query()
            .filter(CategoryProduct::product_id.eq(self.id))
            .get()
            .await?
            .into_iter()
            .map(|row| row.category_id)
            .collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Ok(Category::query()
            .filter(Category::id.is_in(ids) & Category::kept())
            .order_by(Category::id.asc())
            .get()
            .await?)
    }

    /// Files the product under `categories` (the PHP `categories()->attach()`); a category it is
    /// already in stays as it is.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn attach_categories(&self, categories: &[i64]) -> Result<(), ShopsError> {
        CategoryProduct::attach(self.id, categories).await
    }

    /// Takes the product out of `categories`.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn detach_categories(&self, categories: &[i64]) -> Result<(), ShopsError> {
        CategoryProduct::detach(self.id, categories).await
    }

    /// Files the product under exactly `categories` (the PHP `categories()->sync()`).
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn sync_categories(&self, categories: &[i64]) -> Result<(), ShopsError> {
        CategoryProduct::sync(self.id, categories).await
    }

    /// Starts a review by `author`, flagged as a verified purchase when the bound
    /// [`VerifiedPurchaseResolver`](crate::VerifiedPurchaseResolver) says so; chain the setters
    /// and `create()`.
    ///
    /// # Errors
    ///
    /// The resolver's error.
    pub async fn review(&self, author: ModelRef) -> Result<PendingReview, ShopsError> {
        let verified = crate::services::verified_purchase_resolver()
            .await?
            .verified(&author, self)
            .await?;
        let pending = self.add_review(author);
        Ok(if verified { pending.verified() } else { pending })
    }

    /// The featured image.
    ///
    /// # Errors
    ///
    /// A media-library error.
    pub async fn featured_image(&self) -> Result<Option<Media>, ShopsError> {
        Ok(self.first_media(&ShopsConfig::current().featured_bucket).await?)
    }

    /// The featured image's URL (`variant` when generated, else the original); the bucket's
    /// fallback URL, else `""`, without one.
    ///
    /// # Errors
    ///
    /// A media-library error.
    pub async fn featured_image_url(&self, variant: &str) -> Result<String, ShopsError> {
        let bucket = ShopsConfig::current().featured_bucket;
        let image = self.first_media(&bucket).await?;
        media::url(self.media_owner(), &bucket, image.as_ref(), variant).await
    }

    /// The gallery images, in order.
    ///
    /// # Errors
    ///
    /// A media-library error.
    pub async fn gallery_images(&self) -> Result<Vec<Media>, ShopsError> {
        Ok(self.get_media(&ShopsConfig::current().gallery_bucket).await?)
    }

    /// The gallery images' URLs (`variant` where generated, else the originals).
    ///
    /// # Errors
    ///
    /// A media-library error.
    pub async fn gallery_urls(&self, variant: &str) -> Result<Vec<String>, ShopsError> {
        let bucket = ShopsConfig::current().gallery_bucket;
        let mut urls = Vec::new();
        for image in self.get_media(&bucket).await? {
            urls.push(media::url(self.media_owner(), &bucket, Some(&image), variant).await?);
        }
        Ok(urls)
    }

    /// The image for `og:image` / schema.org `Product.image`: the featured image, else the first
    /// gallery image, else `""`.
    ///
    /// # Errors
    ///
    /// A media-library error.
    pub async fn seo_image_url(&self, variant: &str) -> Result<String, ShopsError> {
        let featured = self.featured_image_url(variant).await?;
        if !featured.is_empty() {
            return Ok(featured);
        }
        Ok(self.gallery_urls(variant).await?.into_iter().next().unwrap_or_default())
    }

    /// Soft-deletes the product; the product as saved.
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

    /// Restores a soft-deleted product; the product as saved.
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

/// The (kept) shop with key `id`.
pub(crate) async fn shop_of(id: Option<i64>) -> Result<Option<Shop>, ShopsError> {
    match id {
        Some(id) => Ok(Shop::query().filter(Shop::id.eq(id) & Shop::kept()).first().await?),
        None => Ok(None),
    }
}

/// Builds products: a three-word name and a sentence, sometimes published; states
/// [`published`](Self::published), [`unpublished`](Self::unpublished),
/// [`for_shop`](Self::for_shop), [`with_price`](Self::with_price) and
/// [`with_variant`](Self::with_variant). The default variant comes from the `created` listener.
#[factory(Product)]
pub struct ProductFactory;

impl ProductFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Product> {
        let name = Translations::single(super::locale(), fake.words(3));
        let description = Some(Translations::single(super::locale(), fake.sentence()));
        create!(Product { name, description })
    }

    /// Published a day ago.
    #[must_use]
    pub fn published(self) -> Self {
        self.state(|product, _| product.published_at(now() - SignedDuration::from_hours(24)))
    }

    /// Not published.
    #[must_use]
    pub fn unpublished(self) -> Self {
        self.state(|product, _| product.published_at(None::<Timestamp>))
    }

    /// In the shop with key `shop`.
    #[must_use]
    pub fn for_shop(self, shop: i64) -> Self {
        self.state(move |product, _| product.shop_id(Some(shop)))
    }

    /// The default variant priced at `minor` units of `currency` (`"EUR"`, `"USD"`, …). An
    /// unknown currency or a price the money columns refuse fails the create.
    #[must_use]
    pub fn with_price(self, minor: i64, currency: &str) -> Self {
        let currency = currency.to_owned();
        self.after_creating(move |product| {
            let currency = currency.clone();
            async move {
                let price = Money::of_minor(minor, currency.as_str()).map_err(|e| framework(ShopsError::from(e)))?;
                if let Some(variant) = product.default_variant().await.map_err(framework)? {
                    variant.set_price(&price).await.map_err(framework)?;
                }
                Ok(())
            }
        })
    }

    /// The product's only variant built by `variant` (the default variant is removed first).
    #[must_use]
    pub fn with_variant(self, variant: ProductVariantFactory) -> Self {
        self.after_creating(move |product| {
            let variant = variant.clone();
            async move {
                ProductVariant::query()
                    .filter(ProductVariant::product_id.eq(product.id))
                    .delete()
                    .await?;
                variant.for_(ProductVariant::parent, product).create().await?;
                Ok(())
            }
        })
    }
}
