use coupons_for_rust_laravel::coupons;
use laravel::model::{create, update};
use money_for_rust_laravel::{Money, MoneyColumns};

use crate::actions::{AddOrderItem, ClearCart, ReserveStock, fire, lock_variants, transaction};
use crate::data::PlaceOrderData;
use crate::enums::Status;
use crate::error::ShopsError;
use crate::events::OrderPlaced;
use crate::models::{Cart, CartItem, Order};

/// How often an insert whose generated number lost a race asks the generator again.
const NUMBER_ATTEMPTS: u32 = 5;

/// Turns a cart into a placed order in one transaction: the order takes the cart's currency,
/// each cart line becomes an order line at the name, SKU, price and tax class the cart
/// snapshotted, stock is reserved (the variants locked in key order first), the buyer (the given customer, else the cart's owner) is
/// linked, a coupon is redeemed and its discount snapshotted, the shipping is quoted (or taken
/// as chosen) and snapshotted, the cart is cleared and [`OrderPlaced`] fires once it commits (a
/// failing listener is reported, never returned: the order is placed).
/// An oversell rolls everything back and leaves the cart as it was.
///
/// The cart row is locked for the whole checkout and its lines are read under that lock, so a
/// double-submitted checkout places one order: the second finds the cart empty and is refused.
#[derive(Clone, Copy, Debug, Default)]
pub struct PlaceOrder;

impl PlaceOrder {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Checks `cart` out with `data`; the placed order.
    ///
    /// # Errors
    ///
    /// [`ShopsError::CheckoutRefused`] for an empty cart (also a double submit's second call), a
    /// line whose variant was deleted, or a negative shipping cost;
    /// [`ShopsError::InsufficientStock`] when a line would oversell; a money error for a shipping
    /// cost or a discount in another currency. Nothing is written then.
    pub async fn execute(&self, cart: &Cart, data: PlaceOrderData) -> Result<Order, ShopsError> {
        Box::pin(transaction(async || {
            // One checkout per cart at a time: a double submit's second checkout waits here, then
            // finds the cart the first one cleared.
            let locked = Cart::query()
                .filter(Cart::id.eq(cart.id))
                .lock_for_update()
                .first()
                .await?
                .unwrap_or_else(|| cart.clone());
            let lines = CartItem::query()
                .filter(CartItem::cart_id.eq(cart.id) & CartItem::kept())
                .order_by(CartItem::id.asc())
                .get()
                .await?;
            if lines.is_empty() {
                return Err(ShopsError::empty_cart(cart.id));
            }
            // The variants before any write that references them: a line's foreign key takes a
            // shared lock on its variant, and two checkouts that each held one while waiting for
            // the other's update lock would deadlock. Key order, as every stock move takes them.
            lock_variants(lines.iter().filter_map(|line| line.product_variant_id)).await?;
            let mut variants = Vec::with_capacity(lines.len());
            for line in &lines {
                match line.variant().await? {
                    Some(variant) => variants.push(variant),
                    None => return Err(ShopsError::line_unavailable(line.id, &line.name)),
                }
            }
            let customer = match &data.customer {
                Some(customer) => Some(crate::support::morph(customer)?),
                None => locked.owner().map(|owner| crate::support::morph(&owner)).transpose()?,
            };
            let order = insert(&locked, &data, customer).await?;
            for (line, variant) in lines.iter().zip(&variants) {
                // The line's own snapshot (the price the customer saw), not today's catalog.
                AddOrderItem::execute(&order, variant, line.quantity, Some(line)).await?;
            }
            ReserveStock::execute(&order).await?;
            let code = data.coupon_code.clone().or_else(|| locked.coupon_code.clone());
            let order = redeem_coupon(order, code.as_deref()).await?;
            let order = snapshot_shipping(order, &data).await?;
            ClearCart::new().execute(cart).await?;
            // Read back so listeners see the snapshots as stored.
            let order = order.reload().await?;
            fire(OrderPlaced { order: order.clone() }).await?;
            Ok(order)
        }))
        .await
    }
}

/// Inserts the order; a generated number that lost a unique race is generated again, each try in
/// a savepoint so a refused insert never poisons the checkout.
async fn insert(
    cart: &Cart,
    data: &PlaceOrderData,
    customer: Option<(String, crate::HostKey)>,
) -> Result<Order, ShopsError> {
    let (customer_type, customer_id) = customer.unzip();
    let mut attempt = 1;
    loop {
        let result = transaction(async || {
            Ok(create!(Order {
                shop_id: cart.shop_id,
                customer_type: customer_type.clone(),
                customer_id,
                status: Status::New,
                currency: cart.currency.clone(),
                billing_address: data.billing.clone(),
                shipping_address: data.shipping.clone(),
                note: data.note.clone(),
            })
            .await?)
        })
        .await;
        match result {
            Err(ShopsError::Framework(error))
                if attempt < NUMBER_ATTEMPTS && laravel::db::is_unique_violation(&error) =>
            {
                attempt += 1;
            }
            other => return other,
        }
    }
}

/// Links and redeems the coupon for the order's goods subtotal, snapshotting the discount it
/// grants. The discount is resolved before the redemption, while the coupon is still redeemable
/// (a single-use coupon is used up by this very redemption), and the redemption runs under the
/// coupon's row lock and has the final say: a coupon it refuses (a racing checkout took the last
/// use) is skipped like any other non-redeemable one. A missing or non-redeemable coupon never
/// blocks checkout.
async fn redeem_coupon(order: Order, code: Option<&str>) -> Result<Order, ShopsError> {
    let Some(code) = code.filter(|code| !code.is_empty()) else {
        return Ok(order);
    };
    let Some(coupon) = coupons().await?.find(code).await? else {
        return Ok(order);
    };
    let price = order.price().await?.subtotal()?;
    let redeemer = order.customer();
    if !coupon.is_redeemable_by(redeemer.as_ref(), Some(&price)).await? {
        return Ok(order);
    }
    let discount = crate::services::discount_resolver()
        .await?
        .resolve(code, &price)
        .await?;
    // The discount column shares the order's currency: a host resolver's amount in another
    // currency is refused (the PHP cast throws), never stored as order-currency units.
    let discount_minor = MoneyColumns::write_in("discount", &discount.discount, &order.money_currency()?)?;
    match coupon.redeem_by(redeemer, price).await {
        Ok(_) => {}
        Err(error) if error.is_not_redeemable() => return Ok(order),
        Err(error) => return Err(error.into()),
    }
    let mut saved = order;
    update!(saved {
        coupon_id: Some(coupon.id),
        discount_minor: Some(discount_minor),
        free_shipping: discount.free_shipping,
        coupon_code: Some(coupon.code.clone()),
    })
    .await?;
    Ok(saved)
}

/// Snapshots the shipping charge: the cost the customer chose, else the bound shipping method's
/// quote for the shipping address (quoted after the lines are added, so it can price them). No
/// address and no chosen cost: no charge.
async fn snapshot_shipping(order: Order, data: &PlaceOrderData) -> Result<Order, ShopsError> {
    let cost: Option<Money> = match (&data.shipping_cost, &data.shipping) {
        (Some(cost), _) => Some(cost.clone()),
        (None, Some(destination)) => Some(
            crate::services::shipping_method()
                .await?
                .quote(&order, destination)
                .await?,
        ),
        (None, None) => None,
    };
    let Some(cost) = cost else {
        return Ok(order);
    };
    crate::support::same_currency(&order.money_currency()?, cost.currency())?;
    if cost.is_negative() {
        return Err(ShopsError::negative_shipping(&cost));
    }
    let (shipping_cost_minor, _) = MoneyColumns::write("shipping_cost", &cost)?;
    let mut saved = order;
    update!(saved {
        shipping_cost_minor: Some(shipping_cost_minor)
    })
    .await?;
    Ok(saved)
}
