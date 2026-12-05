//! The pricing engine (the PHP `Price` / `PriceLine`): line totals, a discount spread over the
//! lines, tax per line on its discounted amount (gross: extracted, net: added), shipping, and the
//! VAT summary, all in exact money.

use money_for_rust_laravel::{Currency, DiscountAllocator, Money, RoundingMode, TaxBreakdown, TaxSummary};

use crate::enums::PriceType;
use crate::error::ShopsError;
use crate::models::Shop;
use crate::quantity;
use crate::tax::{TaxRateValue, TaxResolver};

/// One priced line: a unit price, a quantity (at least 1), a tax class, and the rate it was
/// snapshotted at (none: resolved when the price is).
#[derive(Clone, Debug, PartialEq)]
pub struct PriceLine {
    /// The unit price.
    pub unit_price: Money,
    /// How many.
    pub quantity: i64,
    /// The tax class.
    pub tax_class: String,
    /// The snapshotted rate.
    pub tax_rate: Option<TaxRateValue>,
}

impl PriceLine {
    /// `quantity` × `unit_price`, in the `standard` class.
    ///
    /// # Errors
    ///
    /// [`ShopsError::InvalidQuantity`] for a quantity below 1.
    pub fn new(unit_price: Money, quantity: i64) -> Result<Self, ShopsError> {
        if quantity < quantity::MIN {
            return Err(ShopsError::not_positive(quantity));
        }
        Ok(Self {
            unit_price,
            quantity,
            tax_class: "standard".to_owned(),
            tax_rate: None,
        })
    }

    /// In `tax_class`.
    #[must_use]
    pub fn tax_class(mut self, tax_class: impl Into<String>) -> Self {
        self.tax_class = tax_class.into();
        self
    }

    /// Taxed at `rate` (none: resolved with the price).
    #[must_use]
    pub fn tax_rate(mut self, rate: Option<TaxRateValue>) -> Self {
        self.tax_rate = rate;
        self
    }

    /// The unit price times the quantity.
    ///
    /// # Errors
    ///
    /// A money overflow.
    pub fn line_total(&self) -> Result<Money, ShopsError> {
        Ok(self
            .unit_price
            .multiply(self.quantity, RoundingMode::HalfAwayFromZero)?)
    }
}

/// A price being put together; [`resolve`](Self::resolve) looks up the lines' rates and gives
/// the [`Price`].
#[derive(Clone, Debug)]
#[must_use]
pub struct PriceBuilder {
    lines: Vec<PriceLine>,
    shipping: Money,
    price_type: PriceType,
    discount: Option<Money>,
    free_shipping: bool,
    currency: Option<Currency>,
    shop: Option<Shop>,
    country: Option<String>,
}

impl PriceBuilder {
    /// With a coupon's `discount` (capped at the subtotal).
    pub fn discount(mut self, discount: Option<Money>) -> Self {
        self.discount = discount;
        self
    }

    /// With free shipping (the shipping charge becomes zero).
    pub const fn free_shipping(mut self, free: bool) -> Self {
        self.free_shipping = free;
        self
    }

    /// In `currency` (what an empty price is zero in; default: the shipping's).
    pub fn currency(mut self, currency: Currency) -> Self {
        self.currency = Some(currency);
        self
    }

    /// For `shop` (whose rates the resolver reads).
    pub fn shop(mut self, shop: Option<Shop>) -> Self {
        self.shop = shop;
        self
    }

    /// Shipped to `country` (the rates' destination).
    pub fn country(mut self, country: Option<String>) -> Self {
        self.country = country;
        self
    }

    /// The price, with each line without a snapshotted rate resolved through the bound
    /// [`TaxResolver`].
    ///
    /// # Errors
    ///
    /// The resolver's error.
    pub async fn resolve(self) -> Result<Price, ShopsError> {
        let resolver = crate::services::tax_resolver().await?;
        self.resolve_with(&*resolver).await
    }

    /// The price, with each line without a snapshotted rate resolved through `resolver`.
    ///
    /// # Errors
    ///
    /// The resolver's error.
    pub async fn resolve_with(self, resolver: &dyn TaxResolver) -> Result<Price, ShopsError> {
        let mut rates = Vec::with_capacity(self.lines.len());
        for line in &self.lines {
            rates.push(match &line.tax_rate {
                Some(rate) => rate.clone(),
                None => {
                    resolver
                        .rate_for(self.shop.as_ref(), &line.tax_class, self.country.as_deref())
                        .await?
                }
            });
        }
        let currency = match self.currency {
            Some(currency) => currency,
            None => self.shipping.currency().clone(),
        };
        Ok(Price {
            lines: self.lines,
            rates,
            shipping: self.shipping,
            price_type: self.price_type,
            discount: self.discount,
            free_shipping: self.free_shipping,
            currency,
        })
    }
}

/// A priced set of lines: subtotal, discount, net, tax, shipping and the final amount, in exact
/// money. Every line is taxed on its share of the discount (spread by line total), rounded half
/// away from zero, so the per-rate summary always adds up to the tax.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_field_names)] // `price_type` is the PHP name
pub struct Price {
    lines: Vec<PriceLine>,
    rates: Vec<TaxRateValue>,
    shipping: Money,
    price_type: PriceType,
    discount: Option<Money>,
    free_shipping: bool,
    currency: Currency,
}

impl Price {
    /// A price of `lines` with `shipping`, in `price_type`'s meaning, to finish with the builder.
    #[allow(clippy::new_ret_no_self)] // the PHP `new Price(..)`: a builder, resolved once (async)
    pub fn new(lines: Vec<PriceLine>, shipping: Money, price_type: PriceType) -> PriceBuilder {
        PriceBuilder {
            lines,
            shipping,
            price_type,
            discount: None,
            free_shipping: false,
            currency: None,
            shop: None,
            country: None,
        }
    }

    /// The lines.
    #[must_use]
    pub fn lines(&self) -> &[PriceLine] {
        &self.lines
    }

    /// The rate each line is taxed at, in order.
    #[must_use]
    pub fn rates(&self) -> &[TaxRateValue] {
        &self.rates
    }

    /// The price type.
    #[must_use]
    pub const fn price_type(&self) -> PriceType {
        self.price_type
    }

    /// The quoted shipping, before a free-shipping grant.
    #[must_use]
    pub const fn shipping(&self) -> &Money {
        &self.shipping
    }

    /// Whether shipping is free.
    #[must_use]
    pub const fn is_free_shipping(&self) -> bool {
        self.free_shipping
    }

    /// The currency.
    #[must_use]
    pub const fn currency(&self) -> &Currency {
        &self.currency
    }

    fn line_totals(&self) -> Result<Vec<Money>, ShopsError> {
        self.lines.iter().map(PriceLine::line_total).collect()
    }

    /// The sum of the line totals before any discount, in the price type's meaning.
    ///
    /// # Errors
    ///
    /// Lines in different currencies.
    pub fn subtotal(&self) -> Result<Money, ShopsError> {
        let totals = self.line_totals()?;
        Ok(Money::sum(&totals, Some(&self.currency))?)
    }

    /// The goods after the discount (capped at the subtotal), excluding shipping.
    ///
    /// # Errors
    ///
    /// A currency mismatch.
    pub fn price_after_discount(&self) -> Result<Money, ShopsError> {
        let subtotal = self.subtotal()?;
        match &self.discount {
            Some(discount) if discount.is_positive() => {
                let capped = Money::min([discount, &subtotal])?;
                Ok(subtotal.subtract(&capped)?)
            }
            _ => Ok(subtotal),
        }
    }

    /// The discount taken off.
    ///
    /// # Errors
    ///
    /// A currency mismatch.
    pub fn discount_value(&self) -> Result<Money, ShopsError> {
        Ok(self.subtotal()?.subtract(&self.price_after_discount()?)?)
    }

    /// The tax on the discounted goods (shipping is untaxed).
    ///
    /// # Errors
    ///
    /// A currency mismatch.
    pub fn tax_price(&self) -> Result<Money, ShopsError> {
        let taxes: Vec<Money> = self.breakdowns()?.into_iter().map(|line| line.tax).collect();
        Ok(Money::sum(&taxes, Some(&self.currency))?)
    }

    /// The net value of the discounted goods, excluding shipping.
    ///
    /// # Errors
    ///
    /// A currency mismatch.
    pub fn net_price(&self) -> Result<Money, ShopsError> {
        let goods = self.price_after_discount()?;
        match self.price_type {
            PriceType::Gross => Ok(goods.subtract(&self.tax_price()?)?),
            PriceType::Net => Ok(goods),
        }
    }

    /// The shipping actually charged: zero with free shipping.
    ///
    /// # Errors
    ///
    /// An unknown currency.
    pub fn shipping_cost(&self) -> Result<Money, ShopsError> {
        if self.free_shipping {
            return Ok(Money::zero(self.shipping.currency())?);
        }
        Ok(self.shipping.clone())
    }

    /// What the customer pays: the discounted goods (plus tax for a net catalog) plus shipping.
    ///
    /// # Errors
    ///
    /// A currency mismatch.
    pub fn final_price(&self) -> Result<Money, ShopsError> {
        let mut goods = self.price_after_discount()?;
        if self.price_type == PriceType::Net {
            goods = goods.add(&self.tax_price()?)?;
        }
        Ok(goods.add(&self.shipping_cost()?)?)
    }

    /// Net, tax and gross of the discounted goods per rate: the VAT summary an invoice prints.
    ///
    /// # Errors
    ///
    /// A currency mismatch.
    pub fn tax_summary(&self) -> Result<TaxSummary, ShopsError> {
        Ok(TaxSummary::of(self.breakdowns()?))
    }

    /// One breakdown per line, on its total minus its share of the discount.
    fn breakdowns(&self) -> Result<Vec<TaxBreakdown>, ShopsError> {
        if self.lines.is_empty() {
            return Ok(Vec::new());
        }
        let totals = self.line_totals()?;
        let shares = DiscountAllocator.allocate(&self.discount_value()?, &totals)?;
        let mut breakdowns = Vec::with_capacity(totals.len());
        for ((total, share), rate) in totals.iter().zip(&shares).zip(&self.rates) {
            let taxable = total.subtract(share)?;
            let rate = rate.to_tax_rate()?;
            breakdowns.push(match self.price_type {
                PriceType::Gross => rate.breakdown_from_gross(&taxable, RoundingMode::HalfAwayFromZero)?,
                PriceType::Net => rate.breakdown_from_net(&taxable, RoundingMode::HalfAwayFromZero)?,
            });
        }
        Ok(breakdowns)
    }
}
