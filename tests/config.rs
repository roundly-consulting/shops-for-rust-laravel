//! Settings: the PHP env names, strict readers that stop the boot on junk, the bound services and
//! the media-library registration check.

mod common;

use laravel::testing::prelude::*;
use shops_for_rust_laravel::{
    ConfigTaxResolver, DatabaseTaxResolver, PriceType, ShopsConfig, ShopsServiceProvider, TaxResolver,
};

#[laravel::test]
async fn the_test_application_boots() {
    common::create().boot().await.unwrap_or_else(|error| panic!("{error}"));
}

#[laravel::test]
async fn junk_settings_stop_the_boot() {
    for (key, value, named) in [
        (
            "SHOPS_KEY_TYPE",
            if shops_for_rust_laravel::host_key_type() == "uuid" {
                "ulid"
            } else {
                "uuid"
            },
            "shops.key_type",
        ),
        ("SHOPS_KEY_TYPE", "int", "shops.key_type"),
        ("SHOPS_PRICE_TYPE", "grossy", "shops.pricing.price_type"),
        ("SHOPS_TAX_RATE", "abc", "shops.tax_classes.standard"),
        ("SHOPS_TAX_RATE", "101", "shops.tax_classes.standard"),
        ("SHOPS_TAX_CLASSES", "luxury", "shops.tax_classes"),
        ("SHOPS_TAX_CLASSES", ":5", "shops.tax_classes"),
        ("SHOPS_LOW_STOCK_THRESHOLD", "-1", "shops.inventory.low_stock_threshold"),
        (
            "SHOPS_MEDIA_RESPONSIVE_WIDTHS",
            "320,wide",
            "shops.media.responsive_widths.1",
        ),
        ("SHOPS_MEDIA_MAX_FILE_SIZE", "0", "shops.media.max_file_size"),
        (
            "SHOPS_VERIFIED_PURCHASE_RESOLVER",
            "magic",
            "shops.reviews.verified_purchase_resolver",
        ),
    ] {
        let booted = common::configure_with(&[(key, value)]).create().boot().await;
        let error = booted.expect_err("refused");
        assert!(error.to_string().contains(named), "{key}={value}: {error}");
    }
}

#[laravel::test]
async fn the_catalog_models_must_be_registered_with_the_media_library() {
    let booted = testing_for_rust_laravel::app::configure(
        common::DIR,
        media_library_for_rust_laravel::MediaLibraryServiceProvider::default(),
    )
    .with_providers(|providers| {
        providers.add(money_for_rust_laravel::MoneyServiceProvider);
        providers.add(sluggable_for_rust_laravel::SluggableServiceProvider);
        providers.add(ShopsServiceProvider::new());
    })
    .with_envs(common::environment(&[]))
    .create()
    .boot()
    .await;
    let error = booted.expect_err("refused");
    assert!(error.to_string().contains("media-library models"), "{error}");
}

#[test]
fn the_defaults_hold_outside_an_application() {
    let config = ShopsConfig::current();
    assert_eq!(config.price_type(), PriceType::Gross);
    assert_eq!(config.default_currency(), "EUR");
    assert_eq!(config.low_stock_threshold(), 0);
    assert_eq!(config.store_credit_bucket(), "store_credit");
    assert_eq!(config.media_disk(), None);
    assert!(!config.is_creditable("customer"));
    // The default key type is `bigint`, so a uuid / ulid build needs `SHOPS_KEY_TYPE`.
    assert_eq!(
        config.validate().is_ok(),
        shops_for_rust_laravel::host_key_type() == "bigint"
    );
    let rates = config.tax_rates().expect("rates");
    assert_eq!(rates.first(), Some(&("standard".to_owned(), 20)));
    assert_eq!(
        config.responsive_widths().expect("widths"),
        Some(vec![320, 640, 1024, 1600])
    );
    assert_eq!(config.max_file_size().expect("size"), None);
    assert!(!config.verified_purchases_from_database().expect("resolver"));
}

fn configured() -> Application {
    common::create_with(&[
        ("SHOPS_PRICE_TYPE", "net"),
        ("SHOPS_DEFAULT_CURRENCY", "usd "),
        ("SHOPS_TAX_RATE", "0"),
        ("SHOPS_TAX_CLASSES", "reduced:9, books:5,"),
        ("SHOPS_LOW_STOCK_THRESHOLD", "4"),
        ("SHOPS_MEDIA_DISK", "s3"),
        ("SHOPS_MEDIA_RESPONSIVE_WIDTHS", "100,200"),
        ("SHOPS_MEDIA_MAX_FILE_SIZE", "2048"),
        (
            "SHOPS_VERIFIED_PURCHASE_RESOLVER",
            "RoundlyConsulting\\Shops\\Reviews\\DatabaseVerifiedPurchaseResolver",
        ),
        ("SHOPS_STORE_CREDIT_BUCKET", " wallet "),
        ("SHOPS_FALLBACK_LOCALE", "sk"),
        ("SHOPS_MEDIA_FEATURED_BUCKET", " "),
    ])
}

#[laravel::test(app = configured)]
async fn the_settings_read_the_php_env_names(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let config = ShopsConfig::current();
    assert_eq!(config.price_type(), PriceType::Net);
    assert_eq!(config.default_currency(), "usd");
    assert_eq!(config.low_stock_threshold(), 4);
    assert_eq!(config.media_disk().as_deref(), Some("s3"));
    assert_eq!(config.responsive_widths()?, Some(vec![100, 200]));
    assert_eq!(config.max_file_size()?, Some(2048));
    assert!(config.verified_purchases_from_database()?);
    assert_eq!(config.store_credit_bucket(), "wallet");
    assert_eq!(config.fallback_locale(), "sk");
    assert_eq!(config.featured_bucket, "featured");
    assert!(config.is_creditable("customer"));
    let rates = config.tax_rates()?;
    assert!(rates.contains(&("standard".to_owned(), 0)));
    assert!(rates.contains(&("reduced".to_owned(), 9)));
    assert!(rates.contains(&("books".to_owned(), 5)));

    // The config resolver: whole percent to basis points; an unknown class is standard.
    let books = ConfigTaxResolver.rate_for(None, "books", Some("de")).await?;
    assert_eq!((books.basis_points, books.country.as_deref()), (500, Some("de")));
    assert_eq!(ConfigTaxResolver.rate_for(None, "luxury", None).await?.basis_points, 0);
    // Without a shop, the database resolver is the config one.
    assert_eq!(
        DatabaseTaxResolver.rate_for(None, "reduced", None).await?.basis_points,
        900
    );
    Ok(())
}

fn hosted_tables() -> Application {
    common::create_with(&[("SHOPS_RUN_MIGRATIONS", "false")])
}

#[laravel::test(app = hosted_tables)]
async fn a_host_can_own_the_tables(app: Application) -> laravel::Result<()> {
    let _ = &app;
    assert!(shops_for_rust_laravel::Product::query().count().await.is_err());
    Ok(())
}
