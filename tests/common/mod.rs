//! The test application (money, sluggable, coupons, credits, addresses, reviews, attributes, the
//! media library with the catalog models, and shops), the `Customer` host fixture, and the PHP
//! contract helpers.

#![allow(dead_code, missing_docs)]

use addresses_for_rust_laravel::AddressesServiceProvider;
use attributes_for_rust_laravel::AttributesServiceProvider;
use coupons_for_rust_laravel::CouponsServiceProvider;
use credits_for_rust_laravel::CreditsServiceProvider;
use laravel::foundation::ApplicationBuilder;
use laravel::model::{create, model};
use laravel::testing::prelude::*;
use media_library_for_rust_laravel::MediaLibraryServiceProvider;
use money_for_rust_laravel::TaxBreakdown;
use money_for_rust_laravel::{Money, MoneyServiceProvider};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use reviews_for_rust_laravel::ReviewsServiceProvider;
use serde_json::{Value, json};
use shops_for_rust_laravel::Price;
use shops_for_rust_laravel::{Category, Product, ProductVariant, ShopsServiceProvider};
use sluggable_for_rust_laravel::SluggableServiceProvider;

laravel::db::migrations!(pub fn fixture_migrations = "tests/migrations");

pub const DIR: &str = env!("CARGO_MANIFEST_DIR");

/// The scenario's buyer (morph `customer`, as the PHP morph map names it): it holds addresses and
/// store credit.
#[model(table = "customers", morph = "customer")]
pub struct Customer {
    pub id: shops_for_rust_laravel::HostKey,
    pub name: Option<String>,
    pub created_at: Option<laravel::time::Timestamp>,
    pub updated_at: Option<laravel::time::Timestamp>,
}

pub async fn customer(name: &str) -> laravel::Result<Customer> {
    create!(Customer {
        name: Some(name.to_owned())
    })
    .await
}

pub fn r(customer: &Customer) -> ModelRef {
    ModelRef::of(customer)
}

pub fn eur(minor: i64) -> Money {
    Money::of_minor(minor, "EUR").expect("EUR")
}

pub fn on_sqlite() -> bool {
    std::env::var("DB_CONNECTION").map_or(true, |connection| connection == "sqlite")
}

/// The database (in-memory SQLite unless the CI leg says otherwise), the `sync` queue, the PHP
/// test case's settings, and `envs`.
pub fn environment(envs: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut all = vec![
        (
            "DB_CONNECTION".to_owned(),
            std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned()),
        ),
        (
            "DATABASE_URL".to_owned(),
            std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_owned()),
        ),
        ("QUEUE_CONNECTION".to_owned(), "sync".to_owned()),
        ("APP_FALLBACK_LOCALE".to_owned(), "en".to_owned()),
        ("SLUGGABLE_SUPPORTED_LOCALES".to_owned(), "en,sk".to_owned()),
        ("SLUGGABLE_FALLBACK_LOCALE".to_owned(), "en".to_owned()),
        ("COUPONS_CURRENCY".to_owned(), "EUR".to_owned()),
        ("CREDITS_CURRENCIES".to_owned(), "store_credit:EUR".to_owned()),
        ("REVIEWS_PHOTOS_ENABLED".to_owned(), "false".to_owned()),
        ("MEDIA_RESPONSIVE_WIDTHS".to_owned(), "320,640".to_owned()),
    ];
    // The customer key type this build stores, on shops and on the crates its customers reach.
    for key in [
        "SHOPS_KEY_TYPE",
        "CREDITS_KEY_TYPE",
        "ADDRESSES_KEY_TYPE",
        "COUPONS_KEY_TYPE",
    ] {
        all.push((key.to_owned(), shops_for_rust_laravel::host_key_type().to_owned()));
    }
    all.extend(envs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())));
    all
}

/// The providers a host registers next to the shops provider.
pub fn base(envs: &[(&str, &str)]) -> ApplicationBuilder {
    providers(envs).refresh_database()
}

/// The full application without the per-test transaction: a real database tasks share.
pub fn shared(envs: &[(&str, &str)]) -> ApplicationBuilder {
    providers(envs).with_providers(|providers| {
        providers.add(ShopsServiceProvider::new().creditable::<Customer>());
    })
}

fn providers(envs: &[(&str, &str)]) -> ApplicationBuilder {
    testing_for_rust_laravel::app::configure(
        DIR,
        MediaLibraryServiceProvider::default()
            .model::<Product>()
            .model::<ProductVariant>()
            .model::<Category>(),
    )
    .with_providers(|providers| {
        providers.add(MoneyServiceProvider);
        providers.add(SluggableServiceProvider);
        providers.add(AttributesServiceProvider::new());
        providers.add(CouponsServiceProvider);
        providers.add(CreditsServiceProvider::new());
        providers.add(AddressesServiceProvider);
        providers.add(ReviewsServiceProvider::new());
    })
    .with_envs(environment(envs))
    .with_migrations(fixture_migrations())
}

pub fn configure_with(envs: &[(&str, &str)]) -> ApplicationBuilder {
    base(envs).with_providers(|providers| {
        providers.add(ShopsServiceProvider::new().creditable::<Customer>());
    })
}

pub fn configure() -> ApplicationBuilder {
    configure_with(&[])
}

pub fn create() -> Application {
    configure().create()
}

pub fn create_with(envs: &[(&str, &str)]) -> Application {
    configure_with(envs).create()
}

/// JSON as PHP's `JSON_PRETTY_PRINT` writes it (four spaces), with the trailing newline.
pub fn php_json(value: &Value) -> String {
    let mut out = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut serializer = serde_json::Serializer::with_formatter(&mut out, formatter);
    serde::Serialize::serialize(value, &mut serializer).expect("serializes");
    String::from_utf8(out).expect("utf-8") + "\n"
}

/// Compares byte for byte on SQLite (where the PHP twin wrote the fixture), by content elsewhere:
/// PostgreSQL and MySQL reorder JSON keys.
pub fn assert_golden(name: &str, actual: &Value) {
    if let Ok(dump) = std::env::var("SHOPS_DUMP_GOLDEN") {
        std::fs::write(dump, php_json(actual)).expect("dump");
    }
    if on_sqlite() {
        testing_for_rust_laravel::goldens::assert_bytes_match(DIR, name, php_json(actual).as_bytes());
    } else {
        testing_for_rust_laravel::goldens::assert_json_matches(DIR, name, actual);
    }
}

/// Money as the PHP `toArray()`.
pub fn money(money: &Money) -> Value {
    money.to_json()
}

/// A price as the PHP contract's `shopsContractPrice`.
pub fn price_json(price: &Price) -> Value {
    let summary = price.tax_summary().expect("summary").per_rate().expect("per rate");
    json!({
        "subtotal": money(&price.subtotal().expect("subtotal")),
        "discount": money(&price.discount_value().expect("discount")),
        "after_discount": money(&price.price_after_discount().expect("after discount")),
        "net": money(&price.net_price().expect("net")),
        "tax": money(&price.tax_price().expect("tax")),
        "shipping": money(&price.shipping_cost().expect("shipping")),
        "final": money(&price.final_price().expect("final")),
        "tax_summary": summary.iter().map(|line: &TaxBreakdown| json!({
            "rate": line.rate.percentage().basis_points().expect("basis points"),
            "net": money(&line.net),
            "tax": money(&line.tax),
            "gross": money(&line.gross),
        })).collect::<Vec<_>>(),
    })
}

/// A product with one priced, stocked variant (besides its default one).
pub async fn variant(sku: &str, minor: i64, stock: i64) -> laravel::Result<shops_for_rust_laravel::ProductVariant> {
    use shops_for_rust_laravel::{ProductVariant, Translations};
    let product = create!(Product {
        name: Translations::single("en", sku)
    })
    .await?;
    create!(ProductVariant {
        product_id: product.id,
        sku: sku.to_owned(),
        price_minor: laravel::numeric::Decimal::from(minor),
        currency: "EUR".to_owned(),
        stock,
    })
    .await
}

/// An empty EUR cart.
pub async fn cart() -> laravel::Result<shops_for_rust_laravel::Cart> {
    use shops_for_rust_laravel::Cart;
    create!(Cart {
        currency: "EUR".to_owned()
    })
    .await
}

/// A Berlin address.
pub fn berlin() -> shops_for_rust_laravel::Address {
    shops_for_rust_laravel::Address::new("Ada Lovelace", "1 Hauptstraße", "Berlin", "10115", "DE")
}

/// A small PNG.
pub fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbImage::from_fn(width, height, |x, y| {
        image::Rgb([
            u8::try_from(x % 255).unwrap_or(0),
            u8::try_from(y % 255).unwrap_or(0),
            60,
        ])
    });
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
        .expect("encodes");
    bytes
}
