//! The package settings (`SHOPS_*`).

// One flag per PHP setting: the twin's config keys, not a state machine.
#![allow(clippy::struct_excessive_bools)]

use attributes_for_rust_laravel::AttributeDefinition;
use laravel::config::Section;
use laravel::context::Context;
use package_toolkit_for_rust_laravel::config::{ConfigError, ensure_one_of};

use crate::enums::PriceType;

/// `SHOPS_VERIFIED_PURCHASE_RESOLVER`: never verifies (the default).
pub const VERIFIED_PURCHASES_NULL: &str = "null";
/// `SHOPS_VERIFIED_PURCHASE_RESOLVER`: verifies a buyer with a paid and fulfilled order holding
/// the product.
pub const VERIFIED_PURCHASES_DATABASE: &str = "database";

/// The whole-percent rate each shipped tax class takes when its rate is not set (the PHP
/// `ShopsConfig::TAX_RATE_DEFAULTS`).
pub const TAX_RATE_DEFAULTS: [(&str, u32); 3] = [("standard", 20), ("reduced", 10), ("zero", 0)];

/// The package's settings, read from the environment (the PHP twin's `config/shops.php`).
///
/// Settings the PHP twin keeps in the config file without an env variable read `SHOPS_<KEY>`
/// here (`SHOPS_TAX_CLASSES`, `SHOPS_MEDIA_RESPONSIVE_WIDTHS`, `SHOPS_MEDIA_MAX_FILE_SIZE`); hosts
/// may also change any of them in code with `config.section_mut::<ShopsConfig>()`. A blank value
/// is not set, so the default applies; junk fails the boot (the PHP twin throws on the read).
/// The class-valued PHP settings (tax resolver, payment gateway, shipping method, discount
/// resolver, number generator) are container bindings here: bind your own
/// `Arc<dyn TaxResolver>` (…) in `with_services`.
#[derive(Clone, Debug, Section)]
pub struct ShopsConfig {
    /// Run the package migrations (`SHOPS_RUN_MIGRATIONS`); off when the host owns the tables.
    #[env("SHOPS_RUN_MIGRATIONS", default = true)]
    pub run_migrations: bool,

    /// The key type of the customer / owner / reference columns (`SHOPS_KEY_TYPE`): `bigint`,
    /// `uuid` or `ulid`, any case. The columns are typed at compile time, so it must be the type
    /// this build stores ([`host_key_type`](crate::host_key_type)): `uuid` and `ulid` need the
    /// `uuid-keys` / `ulid-keys` feature.
    #[env("SHOPS_KEY_TYPE", default = "bigint")]
    pub key_type: String,

    /// Whether catalog prices include tax (`SHOPS_PRICE_TYPE`: `gross` or `net`).
    #[env("SHOPS_PRICE_TYPE", default = "gross")]
    pub price_type: String,

    /// The fallback ISO 4217 currency (`SHOPS_DEFAULT_CURRENCY`).
    #[env("SHOPS_DEFAULT_CURRENCY", default = "EUR")]
    pub default_currency: String,

    /// The `standard` tax class's whole-percent rate (`SHOPS_TAX_RATE`; blank: 20).
    #[env("SHOPS_TAX_RATE")]
    pub tax_rate: Option<String>,

    /// More tax classes, or other rates for the shipped ones (`SHOPS_TAX_CLASSES`:
    /// `reduced:10,books:5`; whole percents 0..100).
    #[env("SHOPS_TAX_CLASSES")]
    pub tax_classes: Option<String>,

    /// The available-stock level `StockRanLow` fires at (`SHOPS_LOW_STOCK_THRESHOLD`; at least 0).
    #[env("SHOPS_LOW_STOCK_THRESHOLD")]
    pub low_stock_threshold: Option<String>,

    /// The product featured-image bucket (`SHOPS_MEDIA_FEATURED_BUCKET`).
    #[env("SHOPS_MEDIA_FEATURED_BUCKET", default = "featured")]
    pub featured_bucket: String,

    /// The product gallery bucket (`SHOPS_MEDIA_GALLERY_BUCKET`).
    #[env("SHOPS_MEDIA_GALLERY_BUCKET", default = "gallery")]
    pub gallery_bucket: String,

    /// The variant gallery bucket (`SHOPS_MEDIA_VARIANT_BUCKET`).
    #[env("SHOPS_MEDIA_VARIANT_BUCKET", default = "gallery")]
    pub variant_bucket: String,

    /// The category banner bucket (`SHOPS_MEDIA_BANNER_BUCKET`).
    #[env("SHOPS_MEDIA_BANNER_BUCKET", default = "banner")]
    pub banner_bucket: String,

    /// The catalog disk (`SHOPS_MEDIA_DISK`; blank: the media library's).
    #[env("SHOPS_MEDIA_DISK")]
    pub media_disk: Option<String>,

    /// Whether catalog images are public (`SHOPS_MEDIA_PUBLIC`).
    #[env("SHOPS_MEDIA_PUBLIC", default = true)]
    pub media_public: bool,

    /// The responsive width ladder (`SHOPS_MEDIA_RESPONSIVE_WIDTHS`, a comma list of whole
    /// numbers ≥ 1; blank: none).
    #[env("SHOPS_MEDIA_RESPONSIVE_WIDTHS", default = "320,640,1024,1600")]
    pub media_responsive_widths: String,

    /// The per-image byte cap (`SHOPS_MEDIA_MAX_FILE_SIZE`; blank: none).
    #[env("SHOPS_MEDIA_MAX_FILE_SIZE")]
    pub media_max_file_size: Option<String>,

    /// Which bundled resolver flags a review as a verified purchase
    /// (`SHOPS_VERIFIED_PURCHASE_RESOLVER`: `null` or `database`). A host's own
    /// `Arc<dyn VerifiedPurchaseResolver>` binding wins.
    #[env("SHOPS_VERIFIED_PURCHASE_RESOLVER", default = "null")]
    pub verified_purchase_resolver: String,

    /// The locale a translation falls back to (`SHOPS_FALLBACK_LOCALE`; blank: the application's).
    #[env("SHOPS_FALLBACK_LOCALE")]
    pub fallback_locale: Option<String>,

    /// Keep retired slugs and redirect them (`SHOPS_SLUG_HISTORY`); needs sluggable's history table.
    #[env("SHOPS_SLUG_HISTORY", default = false)]
    pub slug_history: bool,

    /// Pay with the buyer's store credit before the gateway (`SHOPS_ALLOW_STORE_CREDIT`).
    #[env("SHOPS_ALLOW_STORE_CREDIT", default = false)]
    pub allow_store_credit: bool,

    /// The credits bucket store credit lives in (`SHOPS_STORE_CREDIT_BUCKET`).
    #[env("SHOPS_STORE_CREDIT_BUCKET", default = "store_credit")]
    pub store_credit_bucket: String,

    /// Grant a refunded order's total back as store credit (`SHOPS_REFUND_TO_STORE_CREDIT`).
    #[env("SHOPS_REFUND_TO_STORE_CREDIT", default = false)]
    pub refund_to_store_credit: bool,

    /// Copy the primary shipping address into billing when the customer has no billing one
    /// (`SHOPS_BILLING_SAME_AS_SHIPPING`).
    #[env("SHOPS_BILLING_SAME_AS_SHIPPING", default = true)]
    pub billing_same_as_shipping: bool,

    /// The product spec-sheet attribute definitions (the PHP `shops.attributes.definitions`),
    /// registered with [`ShopsServiceProvider::product_attribute`](crate::ShopsServiceProvider::product_attribute).
    pub product_attributes: Vec<AttributeDefinition>,

    /// The morph names of the buyers that hold store credit (the PHP `instanceof Creditable`),
    /// registered with [`ShopsServiceProvider::creditable`](crate::ShopsServiceProvider::creditable).
    pub creditable: Vec<String>,
}

fn blank(value: &str) -> bool {
    value.trim().is_empty()
}

fn or<'a>(value: &'a str, default: &'a str) -> &'a str {
    if blank(value) { default } else { value }
}

fn optional(value: Option<&String>) -> Option<&str> {
    value.map(String::as_str).filter(|value| !blank(value))
}

/// A whole number within `min..=max` (an integer string, nothing else: never cast to 0).
fn integer(key: &str, value: &str, min: i64, max: i64) -> Result<i64, ConfigError> {
    let trimmed = value.trim();
    let digits = trimmed.strip_prefix('-').unwrap_or(trimmed);
    trimmed
        .parse::<i64>()
        .ok()
        .filter(|parsed| {
            !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) && (min..=max).contains(parsed)
        })
        .ok_or_else(|| {
            let expected = if max == i64::MAX {
                format!("expected a whole number of at least {min}")
            } else {
                format!("expected a whole number from {min} to {max}")
            };
            ConfigError::invalid(key, value, expected)
        })
}

impl ShopsConfig {
    /// The settings of the running application; the defaults outside one (a unit test, a raw
    /// Tokio task), never a panic.
    #[must_use]
    pub fn current() -> Self {
        Context::current()
            .and_then(|_| laravel::config().get::<Self>().cloned())
            .unwrap_or_default()
    }

    /// Checks every setting, as the PHP twin's strict readers do one by one.
    ///
    /// # Errors
    ///
    /// The first problem: a key type other than the build's, an unknown price type or resolver, a
    /// junk tax rate, threshold, width or size.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let key_type = or(&self.key_type, "bigint").trim().to_ascii_lowercase();
        ensure_one_of("shops.key_type", &key_type, &["bigint", "uuid", "ulid"])?;
        let compiled = crate::host_key_type();
        if key_type != compiled {
            return Err(ConfigError::invalid(
                "shops.key_type",
                &key_type,
                format!(
                    "expected {compiled}, the type this build stores (enable the `uuid-keys` or `ulid-keys` feature for another)"
                ),
            ));
        }
        self.resolved_price_type()?;
        self.tax_rates()?;
        self.resolved_low_stock_threshold()?;
        self.responsive_widths()?;
        self.max_file_size()?;
        self.verified_purchases_from_database()?;
        Ok(())
    }

    /// The catalog price type.
    ///
    /// # Errors
    ///
    /// A value other than `gross` or `net`.
    pub fn resolved_price_type(&self) -> Result<PriceType, ConfigError> {
        let value = or(&self.price_type, "gross");
        ensure_one_of("shops.pricing.price_type", value, &["net", "gross"])?;
        Ok(if value == "net" {
            PriceType::Net
        } else {
            PriceType::Gross
        })
    }

    /// The catalog price type, `gross` for a junk value (the boot refuses one).
    #[must_use]
    pub fn price_type(&self) -> PriceType {
        self.resolved_price_type().unwrap_or(PriceType::Gross)
    }

    /// The ISO 4217 code new orders, carts and prices default to.
    #[must_use]
    pub fn default_currency(&self) -> String {
        or(&self.default_currency, "EUR").trim().to_owned()
    }

    /// The whole-number tax rates (0..100 %) by class, always including `standard`, in order: the
    /// shipped classes, then the host's. A shipped class whose rate is not set takes its shipped
    /// rate; an explicit `0` stays 0 %.
    ///
    /// # Errors
    ///
    /// A rate that is not a whole number from 0 to 100, or a `SHOPS_TAX_CLASSES` entry without a
    /// `class:rate` shape.
    pub fn tax_rates(&self) -> Result<Vec<(String, u32)>, ConfigError> {
        let mut rates: Vec<(String, u32)> = TAX_RATE_DEFAULTS
            .iter()
            .map(|(class, rate)| ((*class).to_owned(), *rate))
            .collect();
        let mut set = |class: &str, rate: &str| -> Result<(), ConfigError> {
            if blank(rate) {
                return Ok(());
            }
            let parsed = integer(&format!("shops.tax_classes.{class}"), rate, 0, 100)?;
            let parsed = u32::try_from(parsed).unwrap_or_default();
            match rates.iter_mut().find(|(name, _)| name == class) {
                Some(entry) => entry.1 = parsed,
                None => rates.push((class.to_owned(), parsed)),
            }
            Ok(())
        };
        if let Some(classes) = optional(self.tax_classes.as_ref()) {
            for entry in classes.split(',').filter(|entry| !blank(entry)) {
                let Some((class, rate)) = entry.split_once(':') else {
                    return Err(ConfigError::invalid(
                        "shops.tax_classes",
                        entry.trim(),
                        "expected class:rate pairs (reduced:10,books:5)",
                    ));
                };
                let class = class.trim();
                if class.is_empty() {
                    return Err(ConfigError::invalid(
                        "shops.tax_classes",
                        entry.trim(),
                        "expected a class name",
                    ));
                }
                set(class, rate)?;
            }
        }
        if let Some(rate) = optional(self.tax_rate.as_ref()) {
            set("standard", rate)?;
        }
        Ok(rates)
    }

    /// The available-stock level that fires `StockRanLow`; at least 0.
    ///
    /// # Errors
    ///
    /// A value that is not a whole number of at least 0.
    pub fn resolved_low_stock_threshold(&self) -> Result<i64, ConfigError> {
        optional(self.low_stock_threshold.as_ref()).map_or(Ok(0), |value| {
            integer("shops.inventory.low_stock_threshold", value, 0, i64::MAX)
        })
    }

    /// The low-stock threshold, 0 for a junk value (the boot refuses one).
    #[must_use]
    pub fn low_stock_threshold(&self) -> i64 {
        self.resolved_low_stock_threshold().unwrap_or_default()
    }

    /// The catalog disk; none: the media library's.
    #[must_use]
    pub fn media_disk(&self) -> Option<String> {
        optional(self.media_disk.as_ref()).map(|disk| disk.trim().to_owned())
    }

    /// The responsive width ladder in pixels; none when not set.
    ///
    /// # Errors
    ///
    /// A blank or non-integer entry, or one below 1.
    pub fn responsive_widths(&self) -> Result<Option<Vec<u32>>, ConfigError> {
        if blank(&self.media_responsive_widths) {
            return Ok(None);
        }
        let mut widths = Vec::new();
        for (index, entry) in self.media_responsive_widths.split(',').enumerate() {
            let key = format!("shops.media.responsive_widths.{index}");
            let width = integer(&key, entry, 1, i64::from(u32::MAX))?;
            widths.push(u32::try_from(width).unwrap_or(u32::MAX));
        }
        Ok(Some(widths))
    }

    /// The per-image byte cap; none for no cap.
    ///
    /// # Errors
    ///
    /// A value that is not a whole number of at least 1.
    pub fn max_file_size(&self) -> Result<Option<u64>, ConfigError> {
        optional(self.media_max_file_size.as_ref())
            .map(|value| {
                integer("shops.media.max_file_size", value, 1, i64::MAX).map(|size| u64::try_from(size).unwrap_or(1))
            })
            .transpose()
    }

    /// Whether the bundled database resolver flags verified purchases.
    ///
    /// # Errors
    ///
    /// A value other than `null` or `database` (the PHP class names are accepted too).
    pub fn verified_purchases_from_database(&self) -> Result<bool, ConfigError> {
        let value = or(&self.verified_purchase_resolver, VERIFIED_PURCHASES_NULL).trim();
        let name = value.rsplit('\\').next().unwrap_or(value);
        match name {
            "null" | "NullVerifiedPurchaseResolver" => Ok(false),
            "database" | "DatabaseVerifiedPurchaseResolver" => Ok(true),
            _ => Err(ConfigError::not_one_of(
                "shops.reviews.verified_purchase_resolver",
                value,
                &[VERIFIED_PURCHASES_NULL, VERIFIED_PURCHASES_DATABASE],
            )),
        }
    }

    /// The locale a translation falls back to: the configured one, else the application's, else
    /// `en`.
    #[must_use]
    pub fn fallback_locale(&self) -> String {
        if let Some(locale) = optional(self.fallback_locale.as_ref()) {
            return locale.trim().to_owned();
        }
        let app = package_toolkit_for_rust_laravel::locale::config().fallback_locale;
        if blank(&app) { "en".to_owned() } else { app }
    }

    /// The store-credit bucket.
    #[must_use]
    pub fn store_credit_bucket(&self) -> String {
        or(&self.store_credit_bucket, "store_credit").trim().to_owned()
    }

    /// Whether `morph` is a creditable buyer.
    #[must_use]
    pub fn is_creditable(&self, morph: &str) -> bool {
        self.creditable.iter().any(|name| name == morph)
    }

    /// A bucket name, `default` when blank.
    pub(crate) fn bucket(value: &str, default: &str) -> String {
        or(value, default).trim().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_reads_the_tax_classes_strictly() {
        let mut config = ShopsConfig::default();
        assert_eq!(
            config.tax_rates().unwrap(),
            vec![("standard".into(), 20), ("reduced".into(), 10), ("zero".into(), 0)]
        );
        config.tax_rate = Some(" ".into());
        config.tax_classes = Some("reduced:7, books:5,".into());
        assert_eq!(
            config.tax_rates().unwrap(),
            vec![
                ("standard".into(), 20),
                ("reduced".into(), 7),
                ("zero".into(), 0),
                ("books".into(), 5)
            ]
        );
        config.tax_rate = Some("twenty".into());
        assert!(config.tax_rates().is_err());
        config.tax_rate = Some("101".into());
        assert!(config.tax_rates().is_err());
        config.tax_rate = Some("0".into());
        assert_eq!(config.tax_rates().unwrap()[0].1, 0);
        config.tax_classes = Some("books".into());
        assert!(config.tax_rates().is_err());
        config.tax_classes = Some(":5".into());
        assert!(config.tax_rates().is_err());
        config.tax_classes = Some("books:".into());
        assert_eq!(config.tax_rates().unwrap().len(), 3);
    }

    #[test]
    fn it_reads_the_rest_strictly() {
        let mut config = ShopsConfig::default();
        assert_eq!(config.price_type(), PriceType::Gross);
        assert_eq!(config.responsive_widths().unwrap(), Some(vec![320, 640, 1024, 1600]));
        config.media_responsive_widths = String::new();
        assert_eq!(config.responsive_widths().unwrap(), None);
        config.media_responsive_widths = "320,,640".into();
        assert!(config.responsive_widths().is_err());
        config.media_responsive_widths = "0".into();
        assert!(config.validate().is_err());
        config.media_responsive_widths = "320".into();
        config.price_type = "netto".into();
        assert!(config.validate().is_err());
        assert_eq!(config.price_type(), PriceType::Gross);
        config.price_type = "net".into();
        assert_eq!(config.price_type(), PriceType::Net);
        config.low_stock_threshold = Some("-1".into());
        assert!(config.validate().is_err());
        assert_eq!(config.low_stock_threshold(), 0);
        config.low_stock_threshold = Some("3".into());
        assert_eq!(config.low_stock_threshold(), 3);
        config.media_max_file_size = Some("0".into());
        assert!(config.max_file_size().is_err());
        config.media_max_file_size = Some("1024".into());
        assert_eq!(config.max_file_size().unwrap(), Some(1024));
        config.verified_purchase_resolver =
            "RoundlyConsulting\\Shops\\Reviews\\DatabaseVerifiedPurchaseResolver".into();
        assert!(config.verified_purchases_from_database().unwrap());
        config.verified_purchase_resolver = "magic".into();
        assert!(config.validate().is_err());
        config.verified_purchase_resolver = "null".into();
        let other = if crate::host_key_type() == "uuid" {
            "ulid"
        } else {
            "uuid"
        };
        config.key_type = other.into();
        assert!(config.validate().is_err());
        config.key_type = crate::host_key_type().to_uppercase();
        assert!(config.validate().is_ok());
        config.media_disk = Some(" s3 ".into());
        assert_eq!(config.media_disk().as_deref(), Some("s3"));
        config.fallback_locale = Some("sk".into());
        assert_eq!(config.fallback_locale(), "sk");
        config.creditable = vec!["customer".into()];
        assert!(config.is_creditable("customer"));
        assert_eq!(ShopsConfig::bucket(" ", "x"), "x");
    }
}
