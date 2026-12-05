use laravel::db::{Condition, col};
use laravel::model::{BelongsTo, Changes, Draft, Faker, Hooks, IntoCreate, create, factory, model};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use money_for_rust_laravel::Money;

use crate::error::ShopsError;
use crate::models::{Order, ProductVariant};

/// An order line (`order_items`, the PHP `Item`): the cart line's snapshot, plus the tax rate and
/// label it was taxed at when the order was placed.
///
/// Soft-deleted like the PHP twin's; filter [`OrderItem::kept`] in your own queries. Every write
/// of `quantity` must be a line quantity (1 to 32767), as on [`CartItem`](crate::CartItem).
#[model(table = "order_items", morph = "order_item", hooks)]
pub struct OrderItem {
    /// The key.
    pub id: i64,
    /// The shop (the order's, unless given).
    pub shop_id: Option<i64>,
    /// The order.
    pub order_id: i64,
    /// The product (none once it was deleted for good).
    pub product_id: Option<i64>,
    /// The variant (none once it was deleted for good).
    pub product_variant_id: Option<i64>,
    /// The name snapshot.
    pub name: String,
    /// The SKU snapshot.
    pub sku: Option<String>,
    /// How many (1..=32767).
    #[default]
    pub quantity: i64,
    /// The unit price in minor units; read it with [`price`](Self::price).
    #[column("price")]
    #[serde(rename = "price")]
    pub price_minor: Decimal,
    /// The price's currency code.
    pub currency: String,
    /// The tax class.
    #[default]
    pub tax_class: String,
    /// The rate the line was taxed at, in basis points.
    pub tax_rate: Option<i64>,
    /// That rate's label.
    pub tax_label: Option<String>,
    /// Created.
    pub created_at: Option<Timestamp>,
    /// Updated.
    pub updated_at: Option<Timestamp>,
    /// Soft-deleted.
    pub deleted_at: Option<Timestamp>,
    /// The parent row (a relation, for factories and eager loading).
    #[belongs_to(foreign_key = "order_id")]
    #[serde(skip)]
    pub parent: BelongsTo<Order>,
}

impl Hooks for OrderItem {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        super::cart_item::guard_quantity(draft.get(Self::quantity).copied())?;
        // A line belongs to its order's shop; a bound shop only fills an order without one.
        if draft.get(Self::shop_id).copied().flatten().is_none()
            && let Some(order_id) = draft.get(Self::order_id).copied()
            && let Some(order) = Order::query().filter(Order::id.eq(order_id)).first().await?
            && order.shop_id.is_some()
        {
            draft.set(Self::shop_id, order.shop_id);
        }
        super::fill_shop(draft, Self::shop_id).await;
        Ok(())
    }

    #[allow(clippy::unused_async_trait_impl)] // The trait is async; the hook does no I/O.
    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        super::cart_item::guard_quantity(changes.has(Self::quantity).then_some(self.quantity))
    }
}

impl OrderItem {
    /// Rows that aren't soft-deleted.
    #[must_use]
    pub fn kept() -> Condition {
        col("order_items.deleted_at").is_null()
    }

    /// The unit price.
    ///
    /// # Errors
    ///
    /// A stored amount in a currency the money library doesn't know.
    pub fn price(&self) -> Result<Money, ShopsError> {
        crate::support::money("price", &self.price_minor, &self.currency)
    }

    /// The (kept) order.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn order(&self) -> Result<Option<Order>, ShopsError> {
        Ok(Order::query()
            .filter(Order::id.eq(self.order_id) & Order::kept())
            .first()
            .await?)
    }

    /// The (kept) variant, if any.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn variant(&self) -> Result<Option<ProductVariant>, ShopsError> {
        match self.product_variant_id {
            Some(id) => Ok(ProductVariant::query()
                .filter(ProductVariant::id.eq(id) & ProductVariant::kept())
                .first()
                .await?),
            None => Ok(None),
        }
    }
}

/// Soft deletes, as the PHP twin's `SoftDeletes`.
impl OrderItem {
    /// Soft-deletes the order line; the order line as saved.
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

    /// Restores a soft-deleted order line; the order line as saved.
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

/// Builds order lines: a three-word name, a SKU, 1–10 at a EUR price, on a new order; states
/// [`with_eur_price`](Self::with_eur_price) and [`with_usd_price`](Self::with_usd_price).
#[factory(OrderItem)]
pub struct OrderItemFactory;

impl OrderItemFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<OrderItem> {
        create!(OrderItem {
            parent: Order::factory(),
            name: fake.words(3),
            sku: Some(format!("SKU-{}", fake.number(1000..=9999))),
            quantity: fake.number(1..=10),
            price_minor: Decimal::from(fake.number(100..=5000)),
            currency: "EUR".to_owned(),
            tax_class: "standard".to_owned(),
        })
    }

    /// Priced `minor` cents in EUR.
    #[must_use]
    pub fn with_eur_price(self, minor: i64) -> Self {
        self.state(move |item, _| item.currency("EUR").price_minor(Decimal::from(minor)))
    }

    /// Priced `minor` cents in USD.
    #[must_use]
    pub fn with_usd_price(self, minor: i64) -> Self {
        self.state(move |item, _| item.currency("USD").price_minor(Decimal::from(minor)))
    }
}
