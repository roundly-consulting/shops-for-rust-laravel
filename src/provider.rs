//! The service provider: config, the API, the swappable services, the migrations, the
//! listeners and the boot checks.

use std::sync::Arc;

use attributes_for_rust_laravel::AttributeDefinition;
use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use laravel::model::Model;
use media_library_for_rust_laravel::ModelRegistry;
use package_toolkit_for_rust_laravel::config::ConfigError;

use crate::config::ShopsConfig;
use crate::contract::ShopsApi;
use crate::discounts::{CouponPackageDiscountResolver, DiscountResolver};
use crate::error::ShopsError;
use crate::manager::ShopsManager;
use crate::models::{Category, Product, ProductVariant};
use crate::numbers::{DefaultNumberGenerator, NumberGenerator};
use crate::payments::{NullPaymentGateway, PaymentGateway};
use crate::reviews::{DatabaseVerifiedPurchaseResolver, NullVerifiedPurchaseResolver, VerifiedPurchaseResolver};
use crate::shipping::{FreeShippingMethod, ShippingMethod};
use crate::tax::{DatabaseTaxResolver, TaxResolver};

laravel::db::migrations!(fn migrations = "database/migrations");

/// Registers the package: config, the [`ShopsApi`], the bundled services (a host binds its own
/// `Arc<dyn TaxResolver>`, `Arc<dyn PaymentGateway>`, `Arc<dyn ShippingMethod>`,
/// `Arc<dyn DiscountResolver>`, `Arc<dyn NumberGenerator>` or `Arc<dyn VerifiedPurchaseResolver>`
/// in `with_services`), the migrations (unless `SHOPS_RUN_MIGRATIONS` is off) and the listeners.
///
/// Catalog images live in the media library, so [`Product`], [`ProductVariant`] and [`Category`]
/// must be registered with its provider; the application refuses to boot otherwise, and on any
/// invalid setting.
///
/// ```no_run
/// # use shops_for_rust_laravel::{Category, Product, ProductVariant, ShopsServiceProvider};
/// # use media_library_for_rust_laravel::MediaLibraryServiceProvider;
/// # use laravel::model::model;
/// # #[model(morph = "customer")]
/// # pub struct Customer { pub id: i64 }
/// # fn app(builder: laravel::foundation::ApplicationBuilder) -> laravel::foundation::ApplicationBuilder {
/// builder.with_providers(|providers| {
///     providers.add(
///         MediaLibraryServiceProvider::default()
///             .model::<Product>()
///             .model::<ProductVariant>()
///             .model::<Category>(),
///     );
///     providers.add(ShopsServiceProvider::new().creditable::<Customer>());
/// })
/// # }
/// ```
#[derive(Debug, Clone, Default)]
pub struct ShopsServiceProvider {
    product_attributes: Vec<AttributeDefinition>,
    creditable: Vec<String>,
}

impl ShopsServiceProvider {
    /// The provider without product attributes or creditable buyers.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a product spec-sheet attribute (the PHP `shops.attributes.definitions`).
    #[must_use]
    pub fn product_attribute(mut self, definition: AttributeDefinition) -> Self {
        self.product_attributes.push(definition);
        self
    }

    /// Makes `M` a buyer that holds store credit (the PHP `Creditable` contract): it must use the
    /// credits package's `HasCredits`. Others are charged in full.
    #[must_use]
    pub fn creditable<M: Model>(mut self) -> Self {
        self.creditable.push(M::META.morph.to_owned());
        self
    }
}

impl ServiceProvider for ShopsServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        package_toolkit_for_rust_laravel::configure(config, env);
        config.discover(env!("CARGO_CRATE_NAME"), env);
        let section = config.section_mut::<ShopsConfig>();
        // A blank bucket name is not set (the PHP readers fall back the same way).
        section.featured_bucket = ShopsConfig::bucket(&section.featured_bucket, "featured");
        section.gallery_bucket = ShopsConfig::bucket(&section.gallery_bucket, "gallery");
        section.variant_bucket = ShopsConfig::bucket(&section.variant_bucket, "gallery");
        section.banner_bucket = ShopsConfig::bucket(&section.banner_bucket, "banner");
        section
            .product_attributes
            .extend(self.product_attributes.iter().cloned());
        section.creditable.extend(self.creditable.iter().cloned());
    }

    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        let settings = app.config().section::<ShopsConfig>().clone();
        app.instance_as(Arc::new(ShopsManager) as Arc<dyn ShopsApi>);
        app.instance_as(Arc::new(DatabaseTaxResolver) as Arc<dyn TaxResolver>);
        app.instance_as(Arc::new(NullPaymentGateway) as Arc<dyn PaymentGateway>);
        app.instance_as(Arc::new(FreeShippingMethod) as Arc<dyn ShippingMethod>);
        app.instance_as(Arc::new(CouponPackageDiscountResolver) as Arc<dyn DiscountResolver>);
        app.instance_as(Arc::new(DefaultNumberGenerator) as Arc<dyn NumberGenerator>);
        let verified: Arc<dyn VerifiedPurchaseResolver> =
            if settings.verified_purchases_from_database().unwrap_or(false) {
                Arc::new(DatabaseVerifiedPurchaseResolver)
            } else {
                Arc::new(NullVerifiedPurchaseResolver)
            };
        app.instance_as(verified);
        if settings.run_migrations {
            app.migrations().add(migrations());
        }
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        let settings = app.config().section::<ShopsConfig>().clone();
        settings.validate().map_err(ShopsError::InvalidConfiguration)?;
        let registry = laravel::resolve::<ModelRegistry>().await.ok();
        for morph in [
            <Product as Model>::META.morph,
            <ProductVariant as Model>::META.morph,
            <Category as Model>::META.morph,
        ] {
            if registry.as_ref().and_then(|registry| registry.get(morph)).is_none() {
                return Err(ShopsError::InvalidConfiguration(ConfigError::invalid(
                    "media-library models",
                    morph,
                    "Product, ProductVariant and Category registered with the media library \
                     (MediaLibraryServiceProvider::default().model::<Product>().model::<ProductVariant>().model::<Category>())",
                ))
                .into());
            }
        }
        Ok(())
    }
}
