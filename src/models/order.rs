use coupons_for_rust_laravel::Coupon;
use laravel::db::{Condition, col};
use laravel::model::{Draft, Faker, Hooks, IntoCreate, create, factory, model};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use money_for_rust_laravel::{Currency, Money, MoneyColumns};
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

use crate::address::Address;
use crate::config::ShopsConfig;
use crate::enums::{PriceType, Status};
use crate::error::ShopsError;
use crate::models::{OrderItem, Shop, now};
use crate::payments::PaymentResult;
use crate::pricing::{Price, PriceLine};
use crate::tax::TaxRateValue;

/// A placed order: the number (the route key), the status and its timestamps, the currency and
/// price type snapshotted on insert, the discount, shipping and store-credit snapshots, the
/// addresses, an optional customer and its lines.
///
/// Move it through [`shops().order(..)`](crate::OrderHandle) (or the sugar below). Soft-deleted
/// like the PHP twin's; filter [`Order::kept`] in your own queries.
#[model(morph = "order", hooks)]
#[derive(PartialEq)]
pub struct Order {
    /// The key.
    pub id: i64,
    /// The owning shop (filled from [`CurrentShop`](crate::CurrentShop) when not given).
    pub shop_id: Option<i64>,
    /// The redeemed coupon.
    pub coupon_id: Option<i64>,
    /// The customer's morph name.
    pub customer_type: Option<String>,
    /// The customer's key ([`HostKey`](crate::HostKey)).
    pub customer_id: Option<crate::HostKey>,
    /// The human-readable number (from the bound [`NumberGenerator`](crate::NumberGenerator)
    /// when not given).
    #[default]
    pub number: String,
    /// The status.
    #[default]
    pub status: Status,
    /// The currency (its shop's, else the default, when not given).
    #[default]
    pub currency: String,
    /// The catalog price type at insert.
    #[default]
    pub price_type: PriceType,
    /// The store credit applied, in minor units of the order currency.
    #[column("store_credit_applied")]
    #[serde(rename = "store_credit_applied")]
    pub store_credit_applied_minor: Option<Decimal>,
    /// The discount granted at checkout, in minor units.
    #[column("discount")]
    #[serde(rename = "discount")]
    pub discount_minor: Option<Decimal>,
    /// Whether the coupon granted free shipping.
    #[default]
    pub free_shipping: bool,
    /// The redeemed coupon's code.
    pub coupon_code: Option<String>,
    /// The quoted (or chosen) shipping cost, in minor units.
    #[column("shipping_cost")]
    #[serde(rename = "shipping_cost")]
    pub shipping_cost_minor: Option<Decimal>,
    /// Where the invoice goes.
    pub billing_address: Option<Address>,
    /// Where the goods go.
    pub shipping_address: Option<Address>,
    /// A free-form payment note (the gateway's).
    pub payment: Option<String>,
    /// A free-form shipping note (the carrier's).
    pub shipping: Option<String>,
    /// Entered `InProgress`.
    pub in_progress_at: Option<Timestamp>,
    /// Entered `Paid`.
    pub paid_at: Option<Timestamp>,
    /// Entered `Fulfilled`.
    pub fulfilled_at: Option<Timestamp>,
    /// Entered `Canceled`.
    pub canceled_at: Option<Timestamp>,
    /// Entered `Refunded`.
    pub refunded_at: Option<Timestamp>,
    /// When the gateway took the money (set before the move to `Paid`; a retried charge of an
    /// order that has it settles without charging again).
    pub charged_at: Option<Timestamp>,
    /// The gateway's reference for that charge, if it gave one.
    pub payment_reference: Option<String>,
    /// A note.
    pub note: Option<String>,
    /// Created.
    pub created_at: Option<Timestamp>,
    /// Updated.
    pub updated_at: Option<Timestamp>,
    /// Soft-deleted.
    pub deleted_at: Option<Timestamp>,
}

impl Hooks for Order {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        let config = ShopsConfig::current();
        let shop_id = draft.get(Self::shop_id).copied().flatten();
        if draft.get(Self::currency).is_none_or(String::is_empty) {
            // The order's shop's (or the bound shop's) currency, else the default: a placed order
            // keeps it even when SHOPS_DEFAULT_CURRENCY changes later.
            let shop = match shop_id {
                Some(id) => super::product::shop_of(Some(id)).await?,
                None => crate::CurrentShop::get().await?,
            };
            let currency = match shop {
                Some(shop) => shop.money_currency()?.code().to_owned(),
                None => config.default_currency(),
            };
            draft.set(Self::currency, currency);
        }
        if draft.get(Self::price_type).is_none() {
            draft.set(Self::price_type, config.price_type());
        }
        if draft.get(Self::number).is_none_or(String::is_empty) {
            let pending = crate::numbers::PendingOrder {
                shop_id: match shop_id {
                    Some(id) => Some(id),
                    None => crate::CurrentShop::id().await,
                },
            };
            let number = crate::services::number_generator().await?.generate(&pending).await?;
            draft.set(Self::number, number);
        }
        super::fill_shop(draft, Self::shop_id).await;
        Ok(())
    }
}

impl Order {
    /// Rows that aren't soft-deleted.
    #[must_use]
    pub fn kept() -> Condition {
        col("orders.deleted_at").is_null()
    }

    /// Soft-deleted rows only.
    #[must_use]
    pub fn only_trashed() -> Condition {
        col("orders.deleted_at").is_not_null()
    }

    /// Owned by the shop with key `shop`.
    #[must_use]
    pub fn for_shop(shop: i64) -> Condition {
        Self::shop_id.eq(Some(shop))
    }

    /// Placed by `customer` (none for a key this build doesn't store, [`HostKey`](crate::HostKey)).
    #[must_use]
    pub fn for_customer(customer: &ModelRef) -> Condition {
        match crate::support::morph(customer) {
            Ok((kind, id)) => Self::customer_type.eq(Some(kind)) & Self::customer_id.eq(Some(id)),
            Err(_) => laravel::db::any(Vec::<Condition>::new()),
        }
    }

    /// The (kept) order numbered `number`: the PHP route binding.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn find_by_number(number: &str) -> Result<Option<Self>, ShopsError> {
        Ok(Self::query()
            .filter(Self::number.eq(number.to_owned()) & Self::kept())
            .first()
            .await?)
    }

    /// The order as stored now.
    ///
    /// # Errors
    ///
    /// A database error, or [`ShopsError::NotFound`] when the row is gone.
    pub async fn reload(&self) -> Result<Self, ShopsError> {
        Self::query()
            .filter(Self::id.eq(self.id))
            .first()
            .await?
            .ok_or(ShopsError::NotFound {
                model: "order",
                key: self.id,
            })
    }

    /// Whether it is soft-deleted.
    #[must_use]
    pub fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// The order's currency.
    ///
    /// # Errors
    ///
    /// A currency code the money library doesn't know.
    pub fn money_currency(&self) -> Result<Currency, ShopsError> {
        let code = if self.currency.is_empty() {
            ShopsConfig::current().default_currency()
        } else {
            self.currency.clone()
        };
        Ok(Currency::of(&code)?)
    }

    fn money(&self, key: &str, amount: Option<&Decimal>) -> Result<Option<Money>, ShopsError> {
        Ok(MoneyColumns::read(key, amount, Some(self.money_currency()?.code()))?)
    }

    /// The store credit applied.
    ///
    /// # Errors
    ///
    /// A stored amount the money library refuses.
    pub fn store_credit_applied(&self) -> Result<Option<Money>, ShopsError> {
        self.money("store_credit_applied", self.store_credit_applied_minor.as_ref())
    }

    /// The discount granted at checkout.
    ///
    /// # Errors
    ///
    /// A stored amount the money library refuses.
    pub fn discount(&self) -> Result<Option<Money>, ShopsError> {
        self.money("discount", self.discount_minor.as_ref())
    }

    /// The shipping cost snapshotted at checkout.
    ///
    /// # Errors
    ///
    /// A stored amount the money library refuses.
    pub fn shipping_cost(&self) -> Result<Option<Money>, ShopsError> {
        self.money("shipping_cost", self.shipping_cost_minor.as_ref())
    }

    /// The customer, when it has one.
    #[must_use]
    pub fn customer(&self) -> Option<ModelRef> {
        match (&self.customer_type, &self.customer_id) {
            (Some(kind), Some(id)) => Some(ModelRef::new(kind.clone(), crate::keys::to_ref(id))),
            _ => None,
        }
    }

    /// Whether a customer placed it.
    #[must_use]
    pub const fn has_customer(&self) -> bool {
        self.customer_id.is_some()
    }

    /// The order as a host-facing reference.
    #[must_use]
    pub fn model_ref(&self) -> ModelRef {
        ModelRef::new(<Self as laravel::model::Model>::META.morph, RefKey::Int(self.id))
    }

    /// The (kept) shop, if any.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn shop(&self) -> Result<Option<Shop>, ShopsError> {
        super::product::shop_of(self.shop_id).await
    }

    /// The redeemed coupon, if any.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn coupon(&self) -> Result<Option<Coupon>, ShopsError> {
        match self.coupon_id {
            Some(id) => Ok(Coupon::query().filter(Coupon::id.eq(id)).first().await?),
            None => Ok(None),
        }
    }

    /// The (kept) lines, by id.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn items(&self) -> Result<Vec<OrderItem>, ShopsError> {
        Ok(OrderItem::query()
            .filter(OrderItem::order_id.eq(self.id) & OrderItem::kept())
            .order_by(OrderItem::id.asc())
            .get()
            .await?)
    }

    /// The shipping destination's country, if any.
    #[must_use]
    pub fn country(&self) -> Option<String> {
        self.shipping_address
            .as_ref()
            .map(|address| address.country_iso.clone())
            .filter(|country| !country.is_empty())
    }

    /// The order's price from its lines (at the tax rates they were snapshotted at), the shipping
    /// and the discount snapshotted at checkout, in the order's currency and price type. The
    /// coupon is never re-resolved, so a placed order never re-prices.
    ///
    /// # Errors
    ///
    /// A database or money error.
    pub async fn price(&self) -> Result<Price, ShopsError> {
        let mut lines = Vec::new();
        for item in self.items().await? {
            let tax_class = if item.tax_class.is_empty() {
                "standard".to_owned()
            } else {
                item.tax_class.clone()
            };
            let rate = item.tax_rate.map(|basis_points| TaxRateValue {
                basis_points,
                tax_class: tax_class.clone(),
                country: None,
                label: item.tax_label.clone(),
            });
            lines.push(
                PriceLine::new(item.price()?, item.quantity)?
                    .tax_class(tax_class)
                    .tax_rate(rate),
            );
        }
        let currency = self.money_currency()?;
        let shipping = match self.shipping_cost()? {
            Some(shipping) => shipping,
            None => Money::zero(&currency)?,
        };
        Price::new(lines, shipping, self.price_type)
            .discount(self.discount()?)
            .free_shipping(self.free_shipping)
            .currency(currency)
            .shop(self.shop().await?)
            .country(self.country())
            .resolve()
            .await
    }

    /// The rate a line of `tax_class` is taxed at on this order now: its shop's rates for its
    /// shipping destination (checkout snapshots it onto each line).
    ///
    /// # Errors
    ///
    /// The bound tax resolver's error.
    pub async fn tax_rate_for(&self, tax_class: &str) -> Result<TaxRateValue, ShopsError> {
        let shop = self.shop().await?;
        crate::services::tax_resolver()
            .await?
            .rate_for(shop.as_ref(), tax_class, self.country().as_deref())
            .await
    }

    /// What the gateway settles: the final price minus the store credit applied, never below zero.
    ///
    /// # Errors
    ///
    /// A database or money error.
    pub async fn gateway_amount(&self) -> Result<Money, ShopsError> {
        let final_price = self.price().await?.final_price()?;
        match self.store_credit_applied()? {
            Some(credit) => {
                let zero = Money::zero(final_price.currency())?;
                Ok(Money::max([&zero, &final_price.subtract(&credit)?])?)
            }
            None => Ok(final_price),
        }
    }
}

/// The PHP model's status sugar: each goes through the API ([`shops()`](crate::shops)), so a
/// swapped-in fake records it.
impl Order {
    /// Moves the order to `status`; the order as saved.
    ///
    /// # Errors
    ///
    /// [`ShopsError::IllegalStatusTransition`], or what the move fails with.
    pub async fn transition_to(&self, status: Status) -> Result<Self, ShopsError> {
        crate::shops().await?.transition(self, status).await
    }

    /// Moves the order to `InProgress`.
    ///
    /// # Errors
    ///
    /// As [`transition_to`](Self::transition_to).
    pub async fn mark_in_progress(&self) -> Result<Self, ShopsError> {
        self.transition_to(Status::InProgress).await
    }

    /// Moves the order to `Paid`.
    ///
    /// # Errors
    ///
    /// As [`transition_to`](Self::transition_to).
    pub async fn mark_paid(&self) -> Result<Self, ShopsError> {
        self.transition_to(Status::Paid).await
    }

    /// Moves the order to `Fulfilled`: its reservation becomes a sale.
    ///
    /// # Errors
    ///
    /// As [`transition_to`](Self::transition_to).
    pub async fn mark_fulfilled(&self) -> Result<Self, ShopsError> {
        self.transition_to(Status::Fulfilled).await
    }

    /// Cancels the order: its reservation and store credit come back.
    ///
    /// # Errors
    ///
    /// As [`transition_to`](Self::transition_to).
    pub async fn cancel(&self) -> Result<Self, ShopsError> {
        self.transition_to(Status::Canceled).await
    }

    /// Marks the order refunded.
    ///
    /// # Errors
    ///
    /// As [`transition_to`](Self::transition_to).
    pub async fn refund(&self) -> Result<Self, ShopsError> {
        self.transition_to(Status::Refunded).await
    }

    /// Charges the order (store credit first, then the gateway).
    ///
    /// # Errors
    ///
    /// As [`ShopsApi::charge`](crate::ShopsApi::charge).
    pub async fn charge(&self) -> Result<PaymentResult, ShopsError> {
        crate::shops().await?.charge(self).await
    }
}

/// Soft deletes, as the PHP twin's `SoftDeletes`.
impl Order {
    /// Soft-deletes the order; the order as saved.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn trash(&self) -> Result<Self, crate::error::ShopsError> {
        let mut saved = self.clone();
        laravel::model::update!(saved {
            deleted_at: Some(super::now())
        })
        .await?;
        Ok(saved)
    }

    /// Restores a soft-deleted order; the order as saved.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn restore(&self) -> Result<Self, crate::error::ShopsError> {
        let mut saved = self.clone();
        laravel::model::update!(saved { deleted_at: None }).await?;
        Ok(saved)
    }
}

/// Builds new orders with a note; states for every status and a discount snapshot.
#[factory(Order)]
pub struct OrderFactory;

impl OrderFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Order> {
        create!(Order {
            status: Status::New,
            note: Some(fake.sentence()),
        })
    }

    /// In `status`.
    #[must_use]
    pub fn with_status(self, status: Status) -> Self {
        self.state(move |order, _| order.status(status))
    }

    /// A placed-order discount snapshot: `minor` in `currency`, the free-shipping flag and the
    /// coupon code.
    #[must_use]
    pub fn with_discount(self, minor: i64, currency: &str, free_shipping: bool, coupon_code: Option<&str>) -> Self {
        let currency = currency.to_owned();
        let coupon_code = coupon_code.map(str::to_owned);
        self.state(move |order, _| {
            order
                .currency(currency.clone())
                .discount_minor(Some(Decimal::from(minor)))
                .free_shipping(free_shipping)
                .coupon_code(coupon_code.clone())
        })
    }

    /// In progress since now.
    #[must_use]
    pub fn in_progress(self) -> Self {
        self.state(|order, _| order.status(Status::InProgress).in_progress_at(now()))
    }

    /// Paid now.
    #[must_use]
    pub fn paid(self) -> Self {
        self.state(|order, _| order.status(Status::Paid).in_progress_at(now()).paid_at(now()))
    }

    /// Fulfilled now.
    #[must_use]
    pub fn fulfilled(self) -> Self {
        self.state(|order, _| {
            order
                .status(Status::Fulfilled)
                .in_progress_at(now())
                .paid_at(now())
                .fulfilled_at(now())
        })
    }

    /// Canceled now.
    #[must_use]
    pub fn canceled(self) -> Self {
        self.state(|order, _| order.status(Status::Canceled).canceled_at(now()))
    }

    /// In the shop with key `shop`.
    #[must_use]
    pub fn for_shop(self, shop: i64) -> Self {
        self.state(move |order, _| order.shop_id(Some(shop)))
    }
}
