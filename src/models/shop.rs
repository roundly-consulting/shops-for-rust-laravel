use laravel::db::{Condition, col};
use laravel::model::{Changes, Draft, Faker, Hooks, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use money_for_rust_laravel::Currency;
use sluggable_for_rust_laravel::{ModelSlugs, SlugDefinition, SlugOptions, Sluggable};

use crate::config::ShopsConfig;
use crate::error::ShopsError;
use crate::models::{Category, Product, TaxRate, translate};
use crate::translations::Translations;

/// The tenant every shop-owned record (products, categories, carts, orders, order lines, tax
/// rates) belongs to through its `shop_id`: a translatable name, one unique slug per locale (the
/// route key) and an optional currency. Products, categories, carts, orders and order lines take
/// a missing `shop_id` from the [`CurrentShop`](crate::CurrentShop); a tax rate never does, so
/// create it with its `shop_id` (as in the PHP twin).
///
/// Soft-deleted like the PHP twin's; Laravel Rust has no global scopes, so filter
/// [`Shop::kept`] in your own queries.
#[model(morph = "shop", hooks)]
#[derive(PartialEq)]
pub struct Shop {
    /// The key.
    pub id: i64,
    /// The name per locale.
    pub name: Translations,
    /// The slug per locale (generated from the name, unique across shops).
    #[default]
    pub slug: Translations,
    /// The shop's own currency (none: `SHOPS_DEFAULT_CURRENCY`).
    pub currency: Option<String>,
    /// Created.
    pub created_at: Option<Timestamp>,
    /// Updated.
    pub updated_at: Option<Timestamp>,
    /// Soft-deleted.
    pub deleted_at: Option<Timestamp>,
}

/// Soft-deleted (PHP `SoftDeletes`): the sluggable, attributes and reviews crates hide a trashed
/// row where PHP's scope would.
impl package_toolkit_for_rust_laravel::database::SoftDeletable for Shop {
    const DELETED_AT: Option<&'static str> = Some("deleted_at");
}

impl Sluggable for Shop {
    fn slug_options() -> SlugOptions<Self> {
        let config = ShopsConfig::current();
        SlugOptions::new([SlugDefinition::new(Self::slug)
            .from(Self::name)
            .unique()
            .soft_deletes(Self::deleted_at)
            .fallback_locale(Some(&config.fallback_locale()))
            .keep_history(config.slug_history)
            .route_key(true)])
    }
}

impl Hooks for Shop {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

impl Shop {
    /// Rows that aren't soft-deleted.
    #[must_use]
    pub fn kept() -> Condition {
        col("shops.deleted_at").is_null()
    }

    /// Soft-deleted rows only.
    #[must_use]
    pub fn only_trashed() -> Condition {
        col("shops.deleted_at").is_not_null()
    }

    /// Whether it is soft-deleted.
    #[must_use]
    pub fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// The (kept) shop whose slug is `slug`: in `locale`, or through the locale chain (current,
    /// fallback) for none. The PHP route binding of `/shops/{shop}`.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn find_by_slug(slug: &str, locale: Option<&str>) -> Result<Option<Self>, ShopsError> {
        let condition = ModelSlugs::<Self>::new().where_slug(slug, None, locale).await?;
        Ok(Self::query()
            .filter(Self::kept() & condition)
            .order_by(Self::id.asc())
            .first()
            .await?)
    }

    /// This shop's currency, else the package default.
    ///
    /// # Errors
    ///
    /// A currency code the money library doesn't know.
    pub fn money_currency(&self) -> Result<Currency, ShopsError> {
        let code = self
            .currency
            .as_deref()
            .filter(|code| !code.trim().is_empty())
            .map_or_else(|| ShopsConfig::current().default_currency(), str::to_owned);
        Ok(Currency::of(&code)?)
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

    /// The shop's (kept) products, by id.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn products(&self) -> Result<Vec<Product>, ShopsError> {
        Ok(Product::query()
            .filter(Product::shop_id.eq(Some(self.id)) & Product::kept())
            .order_by(Product::id.asc())
            .get()
            .await?)
    }

    /// The shop's (kept) categories, by id.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn categories(&self) -> Result<Vec<Category>, ShopsError> {
        Ok(Category::query()
            .filter(Category::shop_id.eq(Some(self.id)) & Category::kept())
            .order_by(Category::id.asc())
            .get()
            .await?)
    }

    /// The shop's tax rates, by id.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn tax_rates(&self) -> Result<Vec<TaxRate>, ShopsError> {
        Ok(TaxRate::query()
            .filter(TaxRate::shop_id.eq(Some(self.id)))
            .order_by(TaxRate::id.asc())
            .get()
            .await?)
    }

    /// The shop bound to the running request, job or scoped block, if any (the PHP
    /// `Shop::current()`).
    ///
    /// # Errors
    ///
    /// A database error loading a shop bound by id.
    pub async fn current() -> Result<Option<Self>, ShopsError> {
        crate::CurrentShop::get().await
    }

    /// Soft-deletes the shop; the shop as saved.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn trash(&self) -> Result<Self, ShopsError> {
        let mut saved = self.clone();
        laravel::model::update!(saved {
            deleted_at: Some(super::now())
        })
        .await?;
        Ok(saved)
    }

    /// Restores a soft-deleted shop; the shop as saved.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn restore(&self) -> Result<Self, ShopsError> {
        let mut saved = self.clone();
        laravel::model::update!(saved { deleted_at: None }).await?;
        Ok(saved)
    }
}

/// Builds shops: a company-like name, no own currency; state [`currency`](Self::currency).
#[factory(Shop)]
pub struct ShopFactory;

impl ShopFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Shop> {
        let name = Translations::single(super::locale(), format!("{} {}", fake.word(), fake.word()));
        create!(Shop { name })
    }

    /// A shop with its own currency.
    #[must_use]
    pub fn currency(self, currency: &str) -> Self {
        let currency = currency.to_owned();
        self.state(move |shop, _| shop.currency(Some(currency.clone())))
    }
}
