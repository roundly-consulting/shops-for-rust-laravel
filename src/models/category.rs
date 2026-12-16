use laravel::db::{Condition, col};
use laravel::model::{Changes, Draft, Faker, Hooks, IntoCreate, create, factory, model, update};
use laravel::time::{SignedDuration, Timestamp};
use media_library_for_rust_laravel::{HasMedia, Media, MediaBuckets};
use sluggable_for_rust_laravel::{ModelSlugs, SlugDefinition, SlugOptions, Sluggable};

use crate::config::ShopsConfig;
use crate::error::ShopsError;
use crate::media;
use crate::models::{CategoryProduct, Product, Shop, now, translate};
use crate::translations::Translations;

/// A product category (`product_categories`): a translatable name and description, one slug per
/// locale unique within its shop (the route key), publishing and a banner image.
///
/// Soft-deleted like the PHP twin's; filter [`Category::kept`] in your own queries.
#[model(table = "product_categories", morph = "product_category", hooks)]
#[derive(PartialEq)]
pub struct Category {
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
impl package_toolkit_for_rust_laravel::database::SoftDeletable for Category {
    const DELETED_AT: Option<&'static str> = Some("deleted_at");
}

impl Sluggable for Category {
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

impl Hooks for Category {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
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

impl HasMedia for Category {
    fn register_media_buckets_with(buckets: &mut MediaBuckets, config: &laravel::config::Config) {
        let settings = media::settings(config);
        buckets.add(media::catalog_bucket(&settings.banner_bucket, &settings).single_file());
    }
}

impl Category {
    /// Rows that aren't soft-deleted.
    #[must_use]
    pub fn kept() -> Condition {
        col("product_categories.deleted_at").is_null()
    }

    /// Soft-deleted rows only.
    #[must_use]
    pub fn only_trashed() -> Condition {
        col("product_categories.deleted_at").is_not_null()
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

    /// The (kept) category of `shop` whose slug is `slug`: in `locale`, or through the locale
    /// chain for none. The PHP scoped route binding of `/shops/{shop}/categories/{category}`.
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

    /// The (kept) shop, if any.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn shop(&self) -> Result<Option<Shop>, ShopsError> {
        super::product::shop_of(self.shop_id).await
    }

    /// The (kept) products in the category, by id.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn products(&self) -> Result<Vec<Product>, ShopsError> {
        let ids: Vec<i64> = CategoryProduct::query()
            .filter(CategoryProduct::category_id.eq(self.id))
            .get()
            .await?
            .into_iter()
            .map(|row| row.product_id)
            .collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Ok(Product::query()
            .filter(Product::id.is_in(ids) & Product::kept())
            .order_by(Product::id.asc())
            .get()
            .await?)
    }

    /// The banner image.
    ///
    /// # Errors
    ///
    /// A media-library error.
    pub async fn banner(&self) -> Result<Option<Media>, ShopsError> {
        Ok(self.first_media(&ShopsConfig::current().banner_bucket).await?)
    }

    /// The banner's URL (`variant` when generated, else the original); the bucket's fallback
    /// URL, else `""`, without one.
    ///
    /// # Errors
    ///
    /// A media-library error.
    pub async fn banner_url(&self, variant: &str) -> Result<String, ShopsError> {
        let bucket = ShopsConfig::current().banner_bucket;
        let image = self.first_media(&bucket).await?;
        media::url(self.media_owner(), &bucket, image.as_ref(), variant).await
    }

    /// Soft-deletes the category; the category as saved.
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

    /// Restores a soft-deleted category; the category as saved.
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

/// Builds categories: a three-word name and a sentence; states [`published`](Self::published)
/// and [`unpublished`](Self::unpublished).
#[factory(Category)]
pub struct CategoryFactory;

impl CategoryFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Category> {
        let name = Translations::single(super::locale(), fake.words(3));
        let description = Some(Translations::single(super::locale(), fake.sentence()));
        create!(Category { name, description })
    }

    /// Published a day ago.
    #[must_use]
    pub fn published(self) -> Self {
        self.state(|category, _| category.published_at(now() - SignedDuration::from_hours(24)))
    }

    /// Not published.
    #[must_use]
    pub fn unpublished(self) -> Self {
        self.state(|category, _| category.published_at(None::<Timestamp>))
    }

    /// In the shop with key `shop`.
    #[must_use]
    pub fn for_shop(self, shop: i64) -> Self {
        self.state(move |category, _| category.shop_id(Some(shop)))
    }
}
