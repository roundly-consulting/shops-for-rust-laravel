//! The swappable services (the PHP class-valued settings): each is a container binding a host
//! replaces with its own `Arc<dyn ..>` in `with_services`. Outside an application the bundled
//! default answers.

use std::sync::Arc;

use laravel::context::Context;

use crate::discounts::{CouponPackageDiscountResolver, DiscountResolver};
use crate::error::ShopsError;
use crate::numbers::{DefaultNumberGenerator, NumberGenerator};
use crate::payments::{NullPaymentGateway, PaymentGateway};
use crate::reviews::{NullVerifiedPurchaseResolver, VerifiedPurchaseResolver};
use crate::shipping::{FreeShippingMethod, ShippingMethod};
use crate::tax::{ConfigTaxResolver, TaxResolver};

async fn bound<T: ?Sized + Send + Sync + 'static>(fallback: impl FnOnce() -> Arc<T>) -> Result<Arc<T>, ShopsError> {
    if Context::current().is_none() {
        return Ok(fallback());
    }
    Ok(laravel::resolve::<T>().await?.into())
}

/// The bound tax resolver (default: [`DatabaseTaxResolver`](crate::DatabaseTaxResolver); outside an
/// application: the configured rates).
pub(crate) async fn tax_resolver() -> Result<Arc<dyn TaxResolver>, ShopsError> {
    bound::<dyn TaxResolver>(|| Arc::new(ConfigTaxResolver)).await
}

/// The bound payment gateway (default: [`NullPaymentGateway`]).
pub(crate) async fn payment_gateway() -> Result<Arc<dyn PaymentGateway>, ShopsError> {
    bound::<dyn PaymentGateway>(|| Arc::new(NullPaymentGateway)).await
}

/// The bound shipping method (default: [`FreeShippingMethod`]).
pub(crate) async fn shipping_method() -> Result<Arc<dyn ShippingMethod>, ShopsError> {
    bound::<dyn ShippingMethod>(|| Arc::new(FreeShippingMethod)).await
}

/// The bound discount resolver (default: [`CouponPackageDiscountResolver`]).
pub(crate) async fn discount_resolver() -> Result<Arc<dyn DiscountResolver>, ShopsError> {
    bound::<dyn DiscountResolver>(|| Arc::new(CouponPackageDiscountResolver)).await
}

/// The bound order-number generator (default: [`DefaultNumberGenerator`]).
pub(crate) async fn number_generator() -> Result<Arc<dyn NumberGenerator>, ShopsError> {
    bound::<dyn NumberGenerator>(|| Arc::new(DefaultNumberGenerator)).await
}

/// The bound verified-purchase resolver (default: per `SHOPS_VERIFIED_PURCHASE_RESOLVER`).
pub(crate) async fn verified_purchase_resolver() -> Result<Arc<dyn VerifiedPurchaseResolver>, ShopsError> {
    bound::<dyn VerifiedPurchaseResolver>(|| Arc::new(NullVerifiedPurchaseResolver)).await
}
