//! Discounts: the resolver contract, the coupons-backed resolver and its result.

use coupons_for_rust_laravel::coupons;
use money_for_rust_laravel::{Currency, Discount, Money};
use package_toolkit_for_rust_laravel::async_trait;

use crate::error::ShopsError;

/// What a code takes off a goods subtotal.
#[derive(Clone, Debug, PartialEq)]
pub struct DiscountResult {
    /// The amount off (zero for an unknown or non-redeemable code).
    pub discount: Money,
    /// Whether it grants free shipping.
    pub free_shipping: bool,
    /// The code asked about.
    pub code: Option<String>,
    /// Whether a coupon holds the code.
    pub found: bool,
    /// The coupon's discount rule, when it applies.
    pub source: Option<Discount>,
}

impl DiscountResult {
    /// No discount, for an unknown or inapplicable code.
    ///
    /// # Errors
    ///
    /// An unknown currency.
    pub fn none(currency: &Currency, code: Option<&str>) -> Result<Self, ShopsError> {
        Ok(Self {
            discount: Money::zero(currency)?,
            free_shipping: false,
            code: code.map(str::to_owned),
            found: false,
            source: None,
        })
    }

    /// Whether it takes anything off.
    #[must_use]
    pub fn has_discount(&self) -> bool {
        self.discount.is_positive()
    }
}

/// Turns a code and a goods subtotal into a discount, without recording a redemption. Bind
/// your own as `Arc<dyn DiscountResolver>` in `with_services`.
#[async_trait]
pub trait DiscountResolver: Send + Sync {
    /// What `code` takes off `goods`.
    async fn resolve(&self, code: &str, goods: &Money) -> Result<DiscountResult, ShopsError>;
}

/// The coupons package's coupons (the default binding).
#[derive(Clone, Copy, Debug, Default)]
pub struct CouponPackageDiscountResolver;

#[async_trait]
impl DiscountResolver for CouponPackageDiscountResolver {
    async fn resolve(&self, code: &str, goods: &Money) -> Result<DiscountResult, ShopsError> {
        let Some(coupon) = coupons().await?.find(code).await? else {
            return DiscountResult::none(goods.currency(), Some(code));
        };
        if !coupon.is_redeemable_by(None, Some(goods)).await? {
            return Ok(DiscountResult {
                discount: Money::zero(goods.currency())?,
                free_shipping: false,
                code: Some(code.to_owned()),
                found: true,
                source: None,
            });
        }
        Ok(DiscountResult {
            discount: coupon.preview_discount(goods)?,
            free_shipping: coupon.is_free_shipping(),
            code: Some(code.to_owned()),
            found: true,
            source: Some(coupon.discount(goods.currency())?),
        })
    }
}
