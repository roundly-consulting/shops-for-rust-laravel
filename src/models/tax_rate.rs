use laravel::model::{Changes, Draft, Faker, Hooks, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::error::ShopsError;
use crate::models::Shop;
use crate::tax::{TaxRateValue, normalize_country};

/// A per-shop tax rate in basis points (1900 = 19.00 %), by tax class and optional destination
/// country (stored trimmed and upper-cased, so `de` and `DE` are one country). A default
/// rate answers a class without a country match.
#[model(morph = "tax_rate", hooks)]
#[derive(PartialEq)]
pub struct TaxRate {
    /// The key.
    pub id: i64,
    /// The shop.
    pub shop_id: Option<i64>,
    /// The label invoices print.
    pub name: String,
    /// The tax class.
    #[default]
    pub tax_class: String,
    /// The ISO 3166-1 alpha-2 country (none: any).
    pub country: Option<String>,
    /// The rate in basis points.
    pub rate: i64,
    /// Whether it answers the class without a country match.
    #[default]
    pub is_default: bool,
    /// Higher first.
    #[default]
    pub priority: i64,
    /// Created.
    pub created_at: Option<Timestamp>,
    /// Updated.
    pub updated_at: Option<Timestamp>,
}

impl Hooks for TaxRate {
    #[allow(clippy::unused_async_trait_impl)] // The trait is async; the hook does no I/O.
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        let country = draft.get(Self::country).cloned().flatten();
        draft.set(Self::country, normalize_country(country.as_deref()));
        Ok(())
    }

    #[allow(clippy::unused_async_trait_impl)] // The trait is async; the hook does no I/O.
    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        if changes.has(Self::country) {
            self.country = normalize_country(self.country.as_deref());
        }
        Ok(())
    }
}

impl TaxRate {
    /// A country as the column stores it: trimmed and upper-cased, none for blank (the PHP
    /// mutator).
    #[must_use]
    pub fn normalize(country: Option<&str>) -> Option<String> {
        normalize_country(country)
    }

    /// The rate as a value.
    #[must_use]
    pub fn to_value(&self) -> TaxRateValue {
        TaxRateValue {
            basis_points: self.rate,
            tax_class: self.tax_class.clone(),
            country: self.country.clone(),
            label: Some(self.name.clone()),
        }
    }

    /// The (kept) shop.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn shop(&self) -> Result<Option<Shop>, ShopsError> {
        super::product::shop_of(self.shop_id).await
    }
}

/// Builds tax rates: a 20 % standard rate; states [`default`](Self::default),
/// [`reduced`](Self::reduced) and [`for_country`](Self::for_country).
#[factory(TaxRate)]
pub struct TaxRateFactory;

impl TaxRateFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<TaxRate> {
        create!(TaxRate {
            name: fake.words(2),
            tax_class: "standard".to_owned(),
            country: None,
            rate: 2000,
            is_default: false,
            priority: 0,
        })
    }

    /// The class default.
    #[must_use]
    #[allow(clippy::should_implement_trait)] // the PHP factory state's name
    pub fn default(self) -> Self {
        self.state(|rate, _| rate.is_default(true))
    }

    /// A 10 % `reduced` rate.
    #[must_use]
    pub fn reduced(self) -> Self {
        self.state(|rate, _| rate.tax_class("reduced").rate(1000))
    }

    /// For destination `iso`.
    #[must_use]
    pub fn for_country(self, iso: &str) -> Self {
        let iso = normalize_country(Some(iso));
        self.state(move |rate, _| rate.country(iso.clone()))
    }

    /// In the shop with key `shop`.
    #[must_use]
    pub fn for_shop(self, shop: i64) -> Self {
        self.state(move |rate, _| rate.shop_id(Some(shop)))
    }
}
