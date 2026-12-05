//! Stock: the ledger, signs and availability, reservations, untracked variants and the
//! low-stock crossing.

mod common;

use std::sync::{LazyLock, Mutex};

use laravel::testing::prelude::*;
use shops_for_rust_laravel::events::{StockAdjusted, StockRanLow};
use shops_for_rust_laravel::{Order, ProductVariant, ShopsError, StockAdjustment, StockReason, shops};

use common::variant;

static LOW: LazyLock<Mutex<Vec<(String, i64)>>> = LazyLock::new(Mutex::default);
static ADJUSTED: LazyLock<Mutex<Vec<i64>>> = LazyLock::new(Mutex::default);

fn low() -> Vec<(String, i64)> {
    std::mem::take(&mut *LOW.lock().expect("low"))
}

fn watching() -> Application {
    common::configure_with(&[("SHOPS_LOW_STOCK_THRESHOLD", "3")])
        .with_events(|events, _config| {
            events.listen(async |e: laravel::event::Event<StockRanLow>| {
                LOW.lock().expect("low").push((e.variant.sku.clone(), e.threshold));
                Ok::<(), laravel::Error>(())
            });
            events.listen(async |e: laravel::event::Event<StockAdjusted>| {
                ADJUSTED.lock().expect("adjusted").push(e.adjustment.quantity);
                Ok::<(), laravel::Error>(())
            });
        })
        .create()
}

#[laravel::test(app = common::create)]
async fn receiving_writes_a_ledger_row(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 0).await?;
    let order = Order::factory().create().await?;
    let row = shops()
        .await?
        .inventory(&mug)
        .receive(5, Some(&order.model_ref()), Some("PO-7"))
        .await?;
    assert_eq!(
        (row.quantity, row.reason, row.note.as_deref()),
        (5, StockReason::Received, Some("PO-7"))
    );
    assert_eq!(row.reference(), Some(order.model_ref()));
    assert_eq!(row.variant().await?.map(|variant| variant.id), Some(mug.id));
    assert_eq!(mug.reload().await?.stock, 5);
    assert_eq!(
        StockAdjustment::query().filter(StockAdjustment::kept()).count().await?,
        1
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tracked_variant_cannot_go_below_available(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 2).await?;
    let error = shops()
        .await?
        .inventory(&mug)
        .adjust(-3, Some(StockReason::Sold), None, None)
        .await
        .expect_err("oversold");
    assert!(matches!(
        error,
        ShopsError::InsufficientStock {
            requested: 3,
            available: 2,
            ..
        }
    ));
    assert_eq!(mug.reload().await?.stock, 2);
    assert_eq!(StockAdjustment::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_untracked_variant_never_runs_out(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let product = shops_for_rust_laravel::Product::factory().create().await?;
    let sticker = ProductVariant::factory()
        .untracked()
        .with_eur_price(100)
        .state(move |variant, _| variant.product_id(product.id))
        .create()
        .await?;
    shops().await?.inventory(&sticker).adjust(-50, None, None, None).await?;
    let before = sticker.stock;
    let sticker = sticker.reload().await?;
    assert_eq!(sticker.stock, before - 50);
    assert!(sticker.in_stock(1_000));
    assert!(shops().await?.inventory(&sticker).in_stock(1_000).await?);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn reservations_move_reserved_and_never_below_zero(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 5).await?;
    shops()
        .await?
        .inventory(&mug)
        .adjust(3, Some(StockReason::Reserved), None, None)
        .await?;
    let mug = mug.reload().await?;
    assert_eq!((mug.stock, mug.reserved, mug.available_stock()), (5, 3, 2));
    assert!(
        shops()
            .await?
            .inventory(&mug)
            .adjust(3, Some(StockReason::Reserved), None, None)
            .await
            .is_err()
    );
    shops()
        .await?
        .inventory(&mug)
        .adjust(-10, Some(StockReason::Released), None, None)
        .await?;
    assert_eq!(mug.reload().await?.reserved, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn signs_and_zero_deltas_are_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 5).await?;
    let inventory = shops().await?;
    let inventory = inventory.inventory(&mug);
    for (delta, reason, message) in [
        (
            0,
            StockReason::Manual,
            "A Manual stock adjustment must change the stock, got 0.",
        ),
        (
            -1,
            StockReason::Received,
            "A Received stock adjustment must be positive (it adds stock), got -1.",
        ),
        (
            -1,
            StockReason::Returned,
            "A Returned stock adjustment must be positive (it adds stock), got -1.",
        ),
        (
            2,
            StockReason::Sold,
            "A Sold stock adjustment must be negative (it removes stock), got 2.",
        ),
        (
            2,
            StockReason::Released,
            "A Released stock adjustment must be negative (it removes stock), got 2.",
        ),
    ] {
        let error = inventory
            .adjust(delta, Some(reason), None, None)
            .await
            .expect_err("refused");
        assert_eq!(error.to_string(), message);
    }
    assert!(StockReason::Reserved.affects_reserved());
    assert!(!StockReason::Manual.affects_reserved());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_return_must_come_from_an_order_holding_the_variant(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 5).await?;
    let other = variant("HAT", 500, 5).await?;
    let cart = common::cart().await?;
    shops().await?.cart(&cart).add(&mug, 1).await?;
    let order = shops()
        .await?
        .cart(&cart)
        .checkout(shops_for_rust_laravel::PlaceOrderData::new())
        .await?;

    let row = shops()
        .await?
        .inventory(&mug)
        .returned_from(1, &order, Some("RMA"))
        .await?;
    assert_eq!(row.reason, StockReason::Returned);
    let error = shops()
        .await?
        .inventory(&other)
        .returned_from(1, &order, None)
        .await
        .expect_err("not on the order");
    assert_eq!(
        error.to_string(),
        format!("Variant [HAT] is not on order [{}].", order.number)
    );
    // A return without an order reference is accepted.
    shops().await?.inventory(&other).returned(2, None, None).await?;
    assert_eq!(other.reload().await?.stock, 7);
    Ok(())
}

#[laravel::test(app = watching)]
async fn low_stock_fires_only_on_the_crossing(app: Application) -> laravel::Result<()> {
    let _ = &app;
    low();
    let mug = variant("MUG", 500, 6).await?;
    let inventory = shops().await?;
    inventory.inventory(&mug).adjust(-2, None, None, None).await?; // 4: above
    assert_eq!(low(), [] as [(std::string::String, i64); 0]);
    inventory.inventory(&mug).adjust(-1, None, None, None).await?; // 3: crosses
    assert_eq!(low(), [("MUG".to_owned(), 3)]);
    inventory.inventory(&mug).adjust(-1, None, None, None).await?; // 2: already below
    assert_eq!(low(), [] as [(std::string::String, i64); 0]);
    inventory.inventory(&mug).receive(5, None, None).await?; // 7: back above
    inventory
        .inventory(&mug)
        .adjust(5, Some(StockReason::Reserved), None, None)
        .await?; // available 2: crosses
    assert_eq!(low(), [("MUG".to_owned(), 3)]);

    // Untracked variants never run low.
    let product = shops_for_rust_laravel::Product::factory().create().await?;
    let sticker = ProductVariant::factory()
        .untracked()
        .state(move |variant, _| variant.product_id(product.id))
        .create()
        .await?;
    inventory.inventory(&sticker).adjust(-9, None, None, None).await?;
    assert_eq!(low(), [] as [(std::string::String, i64); 0]);
    assert!(!ADJUSTED.lock().expect("adjusted").is_empty());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_trashed_variant_cannot_be_adjusted(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 5).await?.trash().await?;
    let error = shops()
        .await?
        .inventory(&mug)
        .receive(1, None, None)
        .await
        .expect_err("gone");
    assert!(matches!(error, ShopsError::NotFound { .. }), "{error:?}");
    let mug = mug.restore().await?;
    assert!(!mug.trashed());
    assert_eq!(
        ProductVariant::query()
            .filter(ProductVariant::only_trashed())
            .count()
            .await?,
        0
    );
    Ok(())
}
