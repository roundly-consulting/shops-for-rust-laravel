//! Hardening from the wave-6a bug hunt: lock order, stock bounds, host listeners that fail after
//! the commit, a charge whose settlement fails after the gateway took the money, foreign-currency
//! discounts, line quantity guards, store-credit guards and the verified-purchase query.

// Integer customer keys: string-key builds run `string_keys.rs`.
#![cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]

mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use coupons_for_rust_laravel::Coupon;
use credits_for_rust_laravel::credits_for;
use laravel::model::{Updated, create, update};
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use shops_for_rust_laravel::events::{OrderPlaced, OrderRefunded, OrderStatusChanged, StockAdjusted};
use shops_for_rust_laravel::{
    CartItem, DatabaseVerifiedPurchaseResolver, DiscountResolver, DiscountResult, Order, OrderItem, PaymentGateway,
    PaymentResult, PlaceOrderData, ShopsError, Status, StockAdjustment, VerifiedPurchaseResolver, shops,
};

use common::{cart, eur, r, variant};

static REFUNDED: LazyLock<Mutex<Vec<String>>> = LazyLock::new(Mutex::default);

/// Every host listener of the package's events fails, except the refund one, which records.
fn failing() -> Application {
    common::configure_with(&[("SHOPS_REFUND_TO_STORE_CREDIT", "true")])
        .with_events(|events, _config| {
            events.listen(async |_: laravel::event::Event<OrderPlaced>| {
                Err::<(), laravel::Error>(laravel::Error::msg("placed listener failed"))
            });
            events.listen(async |_: laravel::event::Event<StockAdjusted>| {
                Err::<(), laravel::Error>(laravel::Error::msg("stock listener failed"))
            });
            events.listen(async |_: laravel::event::Event<OrderStatusChanged>| {
                Err::<(), laravel::Error>(laravel::Error::msg("status listener failed"))
            });
            events.listen(async |e: laravel::event::Event<OrderRefunded>| {
                REFUNDED
                    .lock()
                    .expect("refunded")
                    .push(e.order.note.clone().unwrap_or_default());
                Ok::<(), laravel::Error>(())
            });
        })
        .create()
}

#[laravel::test(app = common::create)]
async fn variants_are_locked_in_key_order(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 10).await?;
    let cup = variant("CUP", 300, 10).await?;
    assert!(mug.id < cup.id);
    let cart = cart().await?;
    // The cart holds the higher key first.
    shops().await?.cart(&cart).add(&cup, 1).await?;
    shops().await?.cart(&cart).add(&mug, 1).await?;
    let order = shops().await?.cart(&cart).checkout(PlaceOrderData::new()).await?;
    shops().await?.order(&order).cancel().await?;
    let ledger: Vec<i64> = StockAdjustment::query()
        .order_by(StockAdjustment::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|row| row.product_variant_id)
        .collect();
    // Reserve mug, cup; release mug, cup.
    assert_eq!(ledger, [mug.id, cup.id, mug.id, cup.id]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn stock_stays_within_the_column_range(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 2_000_000_000).await?;
    let api = shops().await?;
    for quantity in [3_000_000_000, 200_000_000] {
        let error = api
            .inventory(&mug)
            .receive(quantity, None, None)
            .await
            .expect_err("out of range");
        assert!(matches!(error, ShopsError::InvalidQuantity(_)), "{error}");
    }
    let error = api
        .inventory(&mug)
        .adjust(-3_000_000_000, None, None, None)
        .await
        .expect_err("out of range");
    assert!(matches!(error, ShopsError::InvalidQuantity(_)), "{error}");
    assert_eq!(mug.reload().await?.stock, 2_000_000_000);
    assert_eq!(StockAdjustment::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = failing)]
async fn a_failing_host_listener_never_fails_a_committed_checkout(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 5).await?;
    let cart = cart().await?;
    shops().await?.cart(&cart).add(&mug, 2).await?;
    let order = shops().await?.cart(&cart).checkout(PlaceOrderData::new()).await?;
    assert_eq!(order.status, Status::New);
    assert_eq!(mug.reload().await?.reserved, 2);
    assert!(cart.items().await?.is_empty());
    Ok(())
}

#[laravel::test(app = failing)]
async fn a_failing_stock_listener_never_invites_a_double_booking(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 0).await?;
    let row = shops().await?.inventory(&mug).receive(10, None, None).await?;
    assert_eq!(row.quantity, 10);
    assert_eq!(mug.reload().await?.stock, 10);
    Ok(())
}

#[laravel::test(app = failing)]
async fn a_failing_status_listener_still_refunds_and_grants_the_credit(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::customer("Ada").await?;
    let ada_id = ada.id;
    let order = Order::factory()
        .paid()
        .state(move |order, _| {
            order
                .note(Some("refund-tag".to_owned()))
                .customer_type(Some("customer".to_owned()))
                .customer_id(Some(ada_id))
        })
        .create()
        .await?;
    let item = OrderItem::factory()
        .state({
            let order_id = order.id;
            move |item, _| item.order_id(order_id).quantity(1)
        })
        .with_eur_price(700)
        .create()
        .await?;
    assert_eq!(item.order_id, order.id);
    let refunded = shops().await?.order(&order).refund().await?;
    assert_eq!(refunded.status, Status::Refunded);
    assert!(REFUNDED.lock().expect("refunded").contains(&"refund-tag".to_owned()));
    let balance = credits_for(r(&ada)).bucket("store_credit").balance(None).await?;
    assert_eq!(balance, 700);
    Ok(())
}

static CHARGES: AtomicUsize = AtomicUsize::new(0);
static FAIL_PAID: AtomicBool = AtomicBool::new(true);

struct Counting;

#[async_trait]
impl PaymentGateway for Counting {
    async fn charge(&self, order: &Order) -> Result<PaymentResult, ShopsError> {
        CHARGES.fetch_add(1, Ordering::SeqCst);
        Ok(PaymentResult::success(
            order.gateway_amount().await?,
            Some("ch_1".to_owned()),
        ))
    }

    async fn refund(&self, _order: &Order, amount: &Money) -> Result<PaymentResult, ShopsError> {
        Ok(PaymentResult::success(amount.clone(), None))
    }
}

/// The gateway takes the money, then the move to `Paid` fails once.
fn settling_fails_once() -> Application {
    common::configure()
        .with_services(|app| {
            app.instance_as(Arc::new(Counting) as Arc<dyn PaymentGateway>);
        })
        .with_events(|events, _config| {
            events.listen_at_dispatch(async |e: laravel::event::Event<Updated<Order>>| {
                if e.model.status == Status::Paid && FAIL_PAID.swap(false, Ordering::SeqCst) {
                    return Err(laravel::Error::msg("the database went away"));
                }
                Ok::<(), laravel::Error>(())
            });
        })
        .create()
}

#[laravel::test(app = settling_fails_once)]
async fn a_charge_retried_after_a_failed_settlement_never_charges_twice(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 5).await?;
    let cart = cart().await?;
    shops().await?.cart(&cart).add(&mug, 1).await?;
    let order = shops().await?.cart(&cart).checkout(PlaceOrderData::new()).await?;

    order.charge().await.expect_err("the settlement failed");
    assert_eq!(CHARGES.load(Ordering::SeqCst), 1);
    assert_ne!(order.reload().await?.status, Status::Paid);

    let result = order.charge().await?;
    assert!(result.successful);
    assert_eq!(result.reference.as_deref(), Some("ch_1"));
    assert_eq!(result.amount, eur(500));
    // The money was taken once.
    assert_eq!(CHARGES.load(Ordering::SeqCst), 1);
    assert_eq!(order.reload().await?.status, Status::Paid);
    Ok(())
}

struct Yen;

#[async_trait]
impl DiscountResolver for Yen {
    async fn resolve(&self, code: &str, _goods: &Money) -> Result<DiscountResult, ShopsError> {
        Ok(DiscountResult {
            discount: Money::of_minor(500, "JPY")?,
            free_shipping: false,
            code: Some(code.to_owned()),
            found: true,
            source: None,
        })
    }
}

fn yen() -> Application {
    common::configure()
        .with_services(|app| {
            app.instance_as(Arc::new(Yen) as Arc<dyn DiscountResolver>);
        })
        .create()
}

#[laravel::test(app = yen)]
async fn a_discount_in_another_currency_is_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    Coupon::factory().percentage(1000).active().code("YEN").create().await?;
    let cart = cart().await?;
    shops()
        .await?
        .cart(&cart)
        .add(&variant("MUG", 1000, 5).await?, 1)
        .await?;
    let error = shops()
        .await?
        .cart(&cart)
        .checkout(PlaceOrderData::new().coupon_code("YEN"))
        .await
        .expect_err("refused");
    assert!(error.money().is_some(), "{error}");
    assert_eq!(Order::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn host_writes_of_a_line_quantity_are_guarded(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let basket = cart().await?;
    for quantity in [0, -5, 40_000] {
        let error = create!(CartItem {
            cart_id: basket.id,
            name: "Mug".to_owned(),
            price_minor: Decimal::from(500),
            currency: "EUR".to_owned(),
            quantity,
        })
        .await
        .expect_err("refused");
        assert!(matches!(ShopsError::lift(error), ShopsError::InvalidQuantity(_)));
    }
    let mut line = create!(CartItem {
        cart_id: basket.id,
        name: "Mug".to_owned(),
        price_minor: Decimal::from(500),
        currency: "EUR".to_owned(),
        quantity: 2,
    })
    .await?;
    let error = update!(line { quantity: 40_000 }).await.expect_err("refused");
    assert!(matches!(ShopsError::lift(error), ShopsError::InvalidQuantity(_)));

    let order = Order::factory().create().await?;
    let error = create!(OrderItem {
        order_id: order.id,
        name: "Mug".to_owned(),
        price_minor: Decimal::from(500),
        currency: "EUR".to_owned(),
        quantity: -5,
    })
    .await
    .expect_err("refused");
    assert!(matches!(ShopsError::lift(error), ShopsError::InvalidQuantity(_)));
    Ok(())
}

fn crediting() -> Application {
    common::create_with(&[("SHOPS_ALLOW_STORE_CREDIT", "true")])
}

#[laravel::test(app = crediting)]
async fn store_credit_is_applied_only_to_a_registered_buyer(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let vendor = ModelRef::new("vendor", RefKey::Int(7));
    credits_for(vendor.clone())
        .bucket("store_credit")
        .modify(1000, None, None)
        .await?;
    let order = Order::factory()
        .state(|order, _| order.customer_type(Some("vendor".to_owned())).customer_id(Some(7)))
        .create()
        .await?;
    OrderItem::factory()
        .state({
            let order_id = order.id;
            move |item, _| item.order_id(order_id).quantity(1)
        })
        .with_eur_price(700)
        .create()
        .await?;
    let error = shops()
        .await?
        .apply_store_credit(&order, None)
        .await
        .expect_err("not creditable");
    assert!(matches!(error, ShopsError::StoreCreditNotCreditable { .. }), "{error}");
    assert_eq!(
        error.to_string(),
        format!(
            "The buyer [vendor#7] of order {} cannot hold store credit: register its model with `creditable::<M>()`.",
            order.number
        )
    );
    assert_eq!(credits_for(vendor).bucket("store_credit").balance(None).await?, 1000);
    assert_eq!(order.reload().await?.store_credit_applied()?, None);
    Ok(())
}

#[laravel::test(app = crediting)]
async fn store_credit_is_applied_only_to_a_chargeable_order(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::customer("Ada").await?;
    credits_for(r(&ada))
        .bucket("store_credit")
        .modify(1000, None, None)
        .await?;
    let ada_id = ada.id;
    for order in [
        Order::factory().canceled(),
        Order::factory().paid(),
        Order::factory().fulfilled(),
    ] {
        let order = order
            .state(move |order, _| {
                order
                    .customer_type(Some("customer".to_owned()))
                    .customer_id(Some(ada_id))
            })
            .create()
            .await?;
        OrderItem::factory()
            .state({
                let order_id = order.id;
                move |item, _| item.order_id(order_id).quantity(1)
            })
            .with_eur_price(700)
            .create()
            .await?;
        let error = shops()
            .await?
            .apply_store_credit(&order, None)
            .await
            .expect_err("not chargeable");
        assert!(
            error.to_string().starts_with("Cannot transition an order from"),
            "{error}"
        );
    }
    assert_eq!(credits_for(r(&ada)).bucket("store_credit").balance(None).await?, 1000);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_verified_purchase_is_one_query(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::customer("Ada").await?;
    let mug = variant("MUG", 500, 5).await?;
    let product = mug.product().await?.expect("product");
    let ada_id = ada.id;
    for _ in 0..3 {
        let order = Order::factory()
            .fulfilled()
            .state(move |order, _| {
                order
                    .customer_type(Some("customer".to_owned()))
                    .customer_id(Some(ada_id))
            })
            .create()
            .await?;
        OrderItem::factory()
            .state({
                let (order_id, product_id) = (order.id, product.id);
                move |item, _| item.order_id(order_id).product_id(Some(product_id))
            })
            .create()
            .await?;
    }
    let product = mug.product().await?.expect("product");
    let queries = Arc::new(AtomicUsize::new(0));
    let counted = queries.clone();
    laravel::db::listen(move |_| {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    assert!(DatabaseVerifiedPurchaseResolver.verified(&r(&ada), &product).await?);
    assert_eq!(queries.load(Ordering::SeqCst), 1);
    let stranger = ModelRef::new("customer", RefKey::Int(ada.id + 100));
    assert!(!DatabaseVerifiedPurchaseResolver.verified(&stranger, &product).await?);
    Ok(())
}
