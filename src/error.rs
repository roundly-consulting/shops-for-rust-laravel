//! The package's one error type, with the PHP twin's exception messages (the PHP package ships no
//! translations, so they stay English).

use addresses_for_rust_laravel::AddressesError;
use attributes_for_rust_laravel::AttributesError;
use coupons_for_rust_laravel::CouponsError;
use credits_for_rust_laravel::CreditsError;
use media_library_for_rust_laravel::MediaError;
use money_for_rust_laravel::{Money, MoneyError};
use package_toolkit_for_rust_laravel::config::ConfigError;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use reviews_for_rust_laravel::ReviewsError;
use sluggable_for_rust_laravel::SluggableError;

use crate::enums::{Status, StockReason};

/// Everything the shops API can fail with.
#[derive(Debug, Clone, thiserror::Error, laravel::errors::Status)]
#[non_exhaustive]
pub enum ShopsError {
    /// `ForeignItemException`: a cart line of another cart, or a return of a variant the order
    /// never held.
    #[error("{0}")]
    #[status(404)]
    ForeignItem(String),

    /// `InvalidQuantityException`: a quantity or stock delta out of range or of the wrong sign.
    #[error("{0}")]
    #[status(422)]
    InvalidQuantity(String),

    /// `InsufficientStockException`: the move would take a tracked variant below zero available.
    #[error("Insufficient stock for variant [{sku}]: requested {requested}, available {available}.")]
    #[status(409)]
    InsufficientStock {
        /// The variant's SKU.
        sku: String,
        /// What was asked for.
        requested: i64,
        /// What is available.
        available: i64,
    },

    /// `CheckoutRefusedException`: an empty cart (a double submit's second checkout), a line
    /// whose variant was removed, or a negative shipping cost. Nothing was written.
    #[error("{message}")]
    #[status(422)]
    CheckoutRefused {
        /// The message.
        message: String,
        /// The unavailable cart line, if that was the reason.
        cart_item: Option<i64>,
    },

    /// `IllegalStatusTransitionException`.
    #[error("Cannot transition an order from [{from}] to [{to}].")]
    #[status(409)]
    IllegalStatusTransition {
        /// The status the order is in.
        from: Status,
        /// The status asked for.
        to: Status,
    },

    /// `StoreCreditAlreadyAppliedException`.
    #[error("Store credit has already been applied to order {number}.")]
    #[status(409)]
    StoreCreditAlreadyApplied {
        /// The order number.
        number: String,
    },

    /// `StoreCreditBucketNotDenominated`: the credits bucket has no currency.
    #[error(
        "The store-credit bucket [{bucket}] is not denominated in a currency: map it in credits.currencies (e.g. '{bucket}' => 'EUR')."
    )]
    #[status(500)]
    StoreCreditBucketNotDenominated {
        /// The bucket.
        bucket: String,
    },

    /// `StoreCreditCurrencyMismatch`: the bucket holds another currency than the order.
    #[error("The store-credit bucket [{bucket}] holds {bucket_currency} and cannot pay an order in {order_currency}.")]
    #[status(500)]
    StoreCreditCurrencyMismatch {
        /// The bucket.
        bucket: String,
        /// Its currency code.
        bucket_currency: String,
        /// The order's currency code.
        order_currency: String,
    },

    /// Store credit asked for an order whose buyer can't hold it: its model was not registered
    /// with `ShopsServiceProvider::creditable::<M>()` (nothing could hand the credit back on a
    /// cancel). PHP enforces it with the `Creditable` type.
    #[error("The buyer [{}#{}] of order {number} cannot hold store credit: register its model with `creditable::<M>()`.", .customer.kind, .customer.id)]
    #[status(422)]
    StoreCreditNotCreditable {
        /// The order number.
        number: String,
        /// The buyer.
        customer: ModelRef,
    },

    /// Store credit asked for an order without a buyer (a guest order): there is no balance to
    /// take it from.
    #[error("Order {number} has no buyer to take store credit from.")]
    #[status(422)]
    StoreCreditNoBuyer {
        /// The order number.
        number: String,
    },

    /// A row the call needs is gone.
    #[error("No [{model}] with key [{key}].")]
    #[status(404)]
    NotFound {
        /// The model's morph name.
        model: &'static str,
        /// The key.
        key: i64,
    },

    /// A host model reference whose key the customer / owner / reference columns don't hold in
    /// its canonical spelling: [`HostKey`](crate::HostKey)s (integers, or UUIDs / ULIDs with the
    /// `uuid-keys` / `ulid-keys` feature, `SHOPS_KEY_TYPE`).
    #[error("Only {} model keys are supported, [{}#{}] given.", crate::keys::described(), .0.kind, .0.id)]
    #[status(422)]
    UnsupportedKey(ModelRef),

    /// An amount the money library refuses (an unknown currency, two currencies combined, …).
    #[error("{0}")]
    #[status(422)]
    Money(laravel::Error),

    /// A slug the sluggable library refuses.
    #[error("{0}")]
    #[status(422)]
    Slug(laravel::Error),

    /// The media library refused an image.
    #[error("{0}")]
    #[status(422)]
    Media(laravel::Error),

    /// Another of our packages failed (coupons, credits, addresses, reviews, attributes).
    #[error("{0}")]
    #[status(500)]
    Package(laravel::Error),

    /// A setting the package can't run with (the PHP `InvalidConfigurationException`).
    #[error("{0}")]
    #[status(500)]
    InvalidConfiguration(ConfigError),

    /// A framework error: the database, the queue or the container failed.
    #[error("{0}")]
    #[status(500)]
    Framework(laravel::Error),
}

impl ShopsError {
    /// "A quantity must be at least 1, got {quantity}."
    #[must_use]
    pub fn not_positive(quantity: i64) -> Self {
        Self::InvalidQuantity(format!("A quantity must be at least 1, got {quantity}."))
    }

    pub(crate) fn zero_delta(reason: StockReason) -> Self {
        Self::InvalidQuantity(format!("A {reason} stock adjustment must change the stock, got 0."))
    }

    pub(crate) fn wrong_sign(reason: StockReason, delta: i64) -> Self {
        let expected = if reason.direction() > 0 {
            "positive (it adds stock)"
        } else {
            "negative (it removes stock)"
        };
        Self::InvalidQuantity(format!("A {reason} stock adjustment must be {expected}, got {delta}."))
    }

    pub(crate) fn delta_out_of_range(delta: i64) -> Self {
        Self::InvalidQuantity(format!(
            "A stock adjustment must be between {} and {}, got {delta}.",
            i32::MIN,
            i32::MAX
        ))
    }

    pub(crate) fn stock_out_of_range(what: &str, sku: &str, value: i128) -> Self {
        Self::InvalidQuantity(format!(
            "{what} for variant [{sku}] must stay between {} and {}, got {value}.",
            i32::MIN,
            i32::MAX
        ))
    }

    pub(crate) fn foreign_line(line: i64, cart: i64) -> Self {
        Self::ForeignItem(format!("Cart line [{line}] does not belong to cart [{cart}]."))
    }

    pub(crate) fn not_on_order(sku: &str, number: &str) -> Self {
        Self::ForeignItem(format!("Variant [{sku}] is not on order [{number}]."))
    }

    pub(crate) fn empty_cart(cart: i64) -> Self {
        Self::CheckoutRefused {
            message: format!("Cart [{cart}] is empty: there is nothing to check out."),
            cart_item: None,
        }
    }

    pub(crate) fn line_unavailable(line: i64, name: &str) -> Self {
        Self::CheckoutRefused {
            message: format!("Cart line [{line}] ({name}) is no longer available: its variant was removed."),
            cart_item: Some(line),
        }
    }

    pub(crate) fn negative_shipping(cost: &Money) -> Self {
        Self::CheckoutRefused {
            message: format!("A shipping cost cannot be negative, got {cost}."),
            cart_item: None,
        }
    }

    /// The package error inside a framework error (one that crossed a transaction, a hook or a
    /// listener), the money / slug / media error it carries, else the framework error itself.
    #[must_use]
    pub fn lift(error: laravel::Error) -> Self {
        if let Some(own) = error.downcast_ref::<Self>() {
            return own.clone();
        }
        if error.downcast_ref::<MoneyError>().is_some() {
            return Self::Money(error);
        }
        if error.downcast_ref::<SluggableError>().is_some() {
            return Self::Slug(error);
        }
        if error.downcast_ref::<MediaError>().is_some() {
            return Self::Media(error);
        }
        if error.downcast_ref::<CouponsError>().is_some()
            || error.downcast_ref::<CreditsError>().is_some()
            || error.downcast_ref::<AddressesError>().is_some()
            || error.downcast_ref::<ReviewsError>().is_some()
            || error.downcast_ref::<AttributesError>().is_some()
        {
            return Self::Package(error);
        }
        Self::Framework(error)
    }

    /// The money library's error, when an amount was refused.
    #[must_use]
    pub fn money(&self) -> Option<&MoneyError> {
        match self {
            Self::Money(error) => error.downcast_ref::<MoneyError>(),
            _ => None,
        }
    }
}

impl From<laravel::Error> for ShopsError {
    fn from(error: laravel::Error) -> Self {
        Self::lift(error)
    }
}

impl From<ConfigError> for ShopsError {
    fn from(error: ConfigError) -> Self {
        Self::InvalidConfiguration(error)
    }
}

impl From<MoneyError> for ShopsError {
    fn from(error: MoneyError) -> Self {
        Self::Money(laravel::Error::from(error))
    }
}

impl From<SluggableError> for ShopsError {
    fn from(error: SluggableError) -> Self {
        Self::Slug(laravel::Error::from(error))
    }
}

impl From<MediaError> for ShopsError {
    fn from(error: MediaError) -> Self {
        match error {
            MediaError::Framework(inner) => Self::lift(inner),
            other => Self::Media(laravel::Error::from(other)),
        }
    }
}

macro_rules! package_errors {
    ($($error:ty),*) => {$(
        impl From<$error> for ShopsError {
            fn from(error: $error) -> Self {
                Self::lift(laravel::Error::from(error))
            }
        }
    )*};
}

package_errors!(
    CouponsError,
    CreditsError,
    AddressesError,
    ReviewsError,
    AttributesError
);

/// The package error as a framework error, unwrapping a framework error it wrapped.
pub(crate) fn framework(error: ShopsError) -> laravel::Error {
    match error {
        ShopsError::Framework(inner) | ShopsError::Package(inner) => inner,
        other => laravel::Error::from(other),
    }
}
