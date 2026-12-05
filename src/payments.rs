//! Payments: the gateway contract, the bundled null gateway and a charge's result.

use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::async_trait;

use crate::error::ShopsError;
use crate::models::Order;

/// What a charge or refund came to.
#[derive(Clone, Debug, PartialEq)]
pub struct PaymentResult {
    /// Whether it went through.
    pub successful: bool,
    /// The amount.
    pub amount: Money,
    /// The gateway's reference.
    pub reference: Option<String>,
    /// The gateway's message (a decline reason).
    pub message: Option<String>,
}

impl PaymentResult {
    /// A successful payment of `amount`.
    #[must_use]
    pub const fn success(amount: Money, reference: Option<String>) -> Self {
        Self {
            successful: true,
            amount,
            reference,
            message: None,
        }
    }

    /// A declined payment of `amount`.
    #[must_use]
    pub const fn failure(amount: Money, message: Option<String>) -> Self {
        Self {
            successful: false,
            amount,
            reference: None,
            message,
        }
    }
}

/// Charges and refunds orders. Bind your vendor's as `Arc<dyn PaymentGateway>` in
/// `with_services`; the package ships only [`NullPaymentGateway`].
#[async_trait]
pub trait PaymentGateway: Send + Sync {
    /// Charges `order.gateway_amount()`: the final price minus the store credit applied. The
    /// package never calls it for a zero balance. A decline is a result, not an error.
    async fn charge(&self, order: &Order) -> Result<PaymentResult, ShopsError>;

    /// Refunds `amount` (at most the gateway amount). Refunds are host-driven: the package never
    /// calls this itself; refund through the gateway, then `order.refund()`.
    async fn refund(&self, order: &Order, amount: &Money) -> Result<PaymentResult, ShopsError>;
}

/// A gateway that always succeeds (the default binding).
#[derive(Clone, Copy, Debug, Default)]
pub struct NullPaymentGateway;

#[async_trait]
impl PaymentGateway for NullPaymentGateway {
    async fn charge(&self, order: &Order) -> Result<PaymentResult, ShopsError> {
        Ok(PaymentResult::success(order.gateway_amount().await?, None))
    }

    async fn refund(&self, _order: &Order, amount: &Money) -> Result<PaymentResult, ShopsError> {
        Ok(PaymentResult::success(amount.clone(), None))
    }
}
