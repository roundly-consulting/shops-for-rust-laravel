//! Tax rates: the value a resolver answers, and the two bundled resolvers.

use money_for_rust_laravel::{Percentage, TaxRate as MoneyTaxRate};
use package_toolkit_for_rust_laravel::async_trait;

use crate::config::ShopsConfig;
use crate::error::ShopsError;
use crate::models::{Shop, TaxRate};

/// A resolved tax rate: basis points (1900 = 19.00 %), the class it answers, the destination it
/// matched (none: any) and the label an invoice prints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxRateValue {
    /// The rate in basis points.
    pub basis_points: i64,
    /// The tax class.
    pub tax_class: String,
    /// The destination country it matched.
    pub country: Option<String>,
    /// The label.
    pub label: Option<String>,
}

impl TaxRateValue {
    /// A rate of `basis_points` for `tax_class`, without a country or label.
    #[must_use]
    pub fn new(basis_points: i64, tax_class: impl Into<String>) -> Self {
        Self {
            basis_points,
            tax_class: tax_class.into(),
            country: None,
            label: None,
        }
    }

    /// No tax.
    #[must_use]
    pub fn zero(tax_class: impl Into<String>) -> Self {
        Self::new(0, tax_class)
    }

    /// With `label`.
    #[must_use]
    pub fn labelled(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The money library's rate, which computes tax on net and in gross amounts exactly.
    ///
    /// # Errors
    ///
    /// A rate the money library refuses (negative).
    pub fn to_tax_rate(&self) -> Result<MoneyTaxRate, ShopsError> {
        let rate = MoneyTaxRate::from_basis_points(self.basis_points)?;
        Ok(match &self.label {
            Some(label) => rate.labelled(label.clone()),
            None => rate,
        })
    }

    /// The rate as a percentage.
    ///
    /// # Errors
    ///
    /// A rate the money library refuses.
    pub fn percentage(&self) -> Result<Percentage, ShopsError> {
        Ok(Percentage::from_basis_points(self.basis_points)?)
    }

    /// Whether it is 0 %.
    #[must_use]
    pub const fn is_zero(&self) -> bool {
        self.basis_points == 0
    }
}

/// Resolves the rate for a shop, tax class and destination country (ISO 3166-1 alpha-2). It
/// always answers a rate: an unmatched lookup ends at a configured floor. Bind your own as
/// `Arc<dyn TaxResolver>` in `with_services`.
#[async_trait]
pub trait TaxResolver: Send + Sync {
    /// The rate for `shop`, `tax_class` and `country`.
    async fn rate_for(
        &self,
        shop: Option<&Shop>,
        tax_class: &str,
        country: Option<&str>,
    ) -> Result<TaxRateValue, ShopsError>;
}

/// The configured whole-percent rates only (`SHOPS_TAX_RATE`, `SHOPS_TAX_CLASSES`); an unknown
/// class takes the `standard` rate.
#[derive(Clone, Copy, Debug, Default)]
pub struct ConfigTaxResolver;

impl ConfigTaxResolver {
    /// The configured rate for `tax_class`.
    ///
    /// # Errors
    ///
    /// A junk configured rate.
    pub fn rate(&self, tax_class: &str, country: Option<&str>) -> Result<TaxRateValue, ShopsError> {
        let rates = ShopsConfig::current().tax_rates()?;
        let percent = rates
            .iter()
            .find(|(class, _)| class == tax_class)
            .or_else(|| rates.iter().find(|(class, _)| class == "standard"))
            .map_or(0, |(_, rate)| *rate);
        Ok(TaxRateValue {
            basis_points: i64::from(percent) * 100,
            tax_class: tax_class.to_owned(),
            country: country.map(str::to_owned),
            label: None,
        })
    }
}

#[async_trait]
impl TaxResolver for ConfigTaxResolver {
    async fn rate_for(
        &self,
        _shop: Option<&Shop>,
        tax_class: &str,
        country: Option<&str>,
    ) -> Result<TaxRateValue, ShopsError> {
        self.rate(tax_class, country)
    }
}

/// Per-shop rates from the `tax_rates` table (the default binding): the rate for the exact
/// destination country, else the class default (a country-less one first), else the class's
/// highest-priority rate, else the configured floor. Without a shop: the configured rates.
#[derive(Clone, Copy, Debug, Default)]
pub struct DatabaseTaxResolver;

#[async_trait]
impl TaxResolver for DatabaseTaxResolver {
    async fn rate_for(
        &self,
        shop: Option<&Shop>,
        tax_class: &str,
        country: Option<&str>,
    ) -> Result<TaxRateValue, ShopsError> {
        let Some(shop) = shop else {
            return ConfigTaxResolver.rate(tax_class, country);
        };
        let rates = TaxRate::query()
            .filter(TaxRate::shop_id.eq(Some(shop.id)) & TaxRate::tax_class.eq(tax_class.to_owned()))
            .order_by(TaxRate::priority.desc())
            .order_by(TaxRate::id.asc())
            .get()
            .await?;
        let country = normalize_country(country);
        let exact = country.as_ref().and_then(|country| {
            rates
                .iter()
                .find(|rate| normalize_country(rate.country.as_deref()).as_ref() == Some(country))
        });
        let default = || {
            rates
                .iter()
                .find(|rate| rate.is_default && rate.country.is_none())
                .or_else(|| rates.iter().find(|rate| rate.is_default))
        };
        match exact.or_else(default).or_else(|| rates.first()) {
            Some(rate) => Ok(rate.to_value()),
            None => ConfigTaxResolver.rate(tax_class, country.as_deref()),
        }
    }
}

/// Upper-cased and trimmed, none for blank: `de`, ` DE ` and `DE` are one country.
#[must_use]
pub fn normalize_country(country: Option<&str>) -> Option<String> {
    let country = country?.trim().to_uppercase();
    (!country.is_empty()).then_some(country)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_and_countries() {
        assert_eq!(normalize_country(Some(" de ")).as_deref(), Some("DE"));
        assert_eq!(normalize_country(Some("  ")), None);
        assert_eq!(normalize_country(None), None);
        let value = TaxRateValue::new(1900, "standard").labelled("VAT");
        assert!(!value.is_zero());
        assert!(TaxRateValue::zero("zero").is_zero());
        assert_eq!(value.to_tax_rate().unwrap().label(), Some("VAT"));
        assert_eq!(value.percentage().unwrap().basis_points().unwrap(), 1900);
        assert_eq!(ConfigTaxResolver.rate("luxury", Some("DE")).unwrap().basis_points, 2000);
        assert_eq!(ConfigTaxResolver.rate("reduced", None).unwrap().basis_points, 1000);
    }
}
