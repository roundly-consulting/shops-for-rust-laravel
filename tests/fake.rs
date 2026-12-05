//! The fake: a spy that forwards to the real manager and records every call, so the model sugar
//! (`cart.add`, `order.cancel`) is seen too.

mod common;

use std::sync::Arc;

use laravel::model::create;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use shops_for_rust_laravel::{
    Address, Cart, CartChange, PlaceOrderData, Product, ProductVariant, ShopsApi, ShopsFake, Status, StockReason,
    Translations, shops,
};

async fn variant(stock: i64) -> laravel::Result<ProductVariant> {
    let product = create!(Product {
        name: Translations::single("en", "Mug")
    })
    .await?;
    create!(ProductVariant {
        product_id: product.id,
        sku: format!("MUG-{}", product.id),
        price_minor: Decimal::from(500),
        currency: "EUR".to_owned(),
        stock,
    })
    .await
}

type Check = Box<dyn Fn(&ShopsFake)>;

fn swap(app: &Application) -> Arc<ShopsFake> {
    let fake = Arc::new(ShopsFake::default());
    app.swap_as(fake.clone() as Arc<dyn ShopsApi>);
    fake
}

#[laravel::test(app = common::create)]
#[allow(clippy::unused_async)] // the test macro runs an async body
async fn it_starts_with_nothing_recorded(app: Application) -> laravel::Result<()> {
    let fake = swap(&app);
    fake.assert_nothing_placed();
    fake.assert_nothing_charged();
    fake.assert_nothing_transitioned();
    fake.assert_nothing_stock_adjusted();
    fake.assert_nothing_cart_changed();
    assert!(fake.placed().is_empty() && fake.charged().is_empty() && fake.adjusted().is_empty());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_records_cart_changes_through_the_helper_and_the_model(app: Application) -> laravel::Result<()> {
    let fake = swap(&app);
    let mug = variant(10).await?;
    let cart = create!(Cart {
        currency: "EUR".to_owned()
    })
    .await?;
    let line = cart.add(&mug, 1).await?;
    shops().await?.cart(&cart).update(&line, 3).await?;
    shops().await?.cart(&cart).remove(&line).await?;
    shops().await?.cart(&cart).clear().await?;

    fake.assert_cart_changed(Some(&cart), Some(CartChange::Added));
    fake.assert_cart_changed(Some(&cart), Some(CartChange::Updated));
    fake.assert_cart_changed(Some(&cart), Some(CartChange::Removed));
    fake.assert_cart_changed(None, Some(CartChange::Cleared));
    fake.assert_cart_changed(None, None);
    assert_eq!(CartChange::Cleared.as_str(), "cleared");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_records_a_checkout_and_not_its_internal_reservations(app: Application) -> laravel::Result<()> {
    let fake = swap(&app);
    let mug = variant(10).await?;
    let cart = create!(Cart {
        currency: "EUR".to_owned()
    })
    .await?;
    cart.add(&mug, 2).await?;
    let order = shops().await?.cart(&cart).checkout(PlaceOrderData::new()).await?;

    fake.assert_order_placed(Some(&cart));
    fake.assert_order_placed(None);
    assert_eq!(fake.placed()[0].order.id, order.id);
    // The reservation is an internal building block: not a recorded adjustment.
    fake.assert_nothing_stock_adjusted();
    assert_eq!(mug.reload().await?.reserved, 2);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_records_transitions_and_charges(app: Application) -> laravel::Result<()> {
    let fake = swap(&app);
    let mug = variant(10).await?;
    let cart = create!(Cart {
        currency: "EUR".to_owned()
    })
    .await?;
    cart.add(&mug, 1).await?;
    let order = shops()
        .await?
        .cart(&cart)
        .checkout(PlaceOrderData::new().shipping(Address::new("Ada", "1 Way", "London", "E1", "GB")))
        .await?;

    let result = shops().await?.order(&order).charge().await?;
    assert!(result.successful);
    fake.assert_charged(Some(&order));
    fake.assert_charged(None);
    assert_eq!(fake.charged()[0].result.amount.to_string(), "5.00 EUR");

    let order = order.reload().await?;
    order.mark_fulfilled().await?;
    fake.assert_transitioned(Some(&order), Some(Status::Fulfilled));
    fake.assert_transitioned(None, None);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_does_not_record_a_refused_transition(app: Application) -> laravel::Result<()> {
    let order = shops_for_rust_laravel::Order::factory().create().await?;
    let fake = swap(&app);
    assert!(order.transition_to(Status::Fulfilled).await.is_err());
    fake.assert_nothing_transitioned();
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_records_stock_adjustments(app: Application) -> laravel::Result<()> {
    let fake = swap(&app);
    let mug = variant(0).await?;
    shops().await?.inventory(&mug).receive(5, None, Some("PO")).await?;
    fake.assert_stock_adjusted(Some(&mug), Some(5), Some(StockReason::Received));
    fake.assert_stock_adjusted(None, None, None);
    assert_eq!(fake.adjusted()[0].delta, 5);
    Ok(())
}

#[test]
#[should_panic(expected = "Expected an order to be placed, but none was.")]
fn a_missing_checkout_fails() {
    ShopsFake::default().assert_order_placed(None);
}

#[test]
#[should_panic(expected = "Expected an order to be charged, but none was.")]
fn a_missing_charge_fails() {
    ShopsFake::default().assert_charged(None);
}

#[test]
#[should_panic(expected = "to be transitioned")]
fn a_missing_transition_fails() {
    ShopsFake::default().assert_transitioned(None, Some(Status::Paid));
}

#[test]
#[should_panic(expected = "to be adjusted")]
fn a_missing_adjustment_fails() {
    ShopsFake::default().assert_stock_adjusted(None, Some(3), Some(StockReason::Sold));
}

#[test]
#[should_panic(expected = "to be changed")]
fn a_missing_cart_change_fails() {
    ShopsFake::default().assert_cart_changed(None, Some(CartChange::Added));
}

#[laravel::test(app = common::create)]
async fn the_nothing_assertions_fail_once_something_happened(app: Application) -> laravel::Result<()> {
    let fake = swap(&app);
    let mug = variant(3).await?;
    let cart = create!(Cart {
        currency: "EUR".to_owned()
    })
    .await?;
    cart.add(&mug, 1).await?;
    let order = shops().await?.cart(&cart).checkout(PlaceOrderData::new()).await?;
    shops().await?.order(&order).charge().await?;
    shops()
        .await?
        .inventory(&mug.reload().await?)
        .receive(1, None, None)
        .await?;
    order.reload().await?.mark_fulfilled().await?;

    let checks: [(&str, Check); 5] = [
        ("placed", Box::new(ShopsFake::assert_nothing_placed)),
        ("charged", Box::new(ShopsFake::assert_nothing_charged)),
        ("transitioned", Box::new(ShopsFake::assert_nothing_transitioned)),
        ("stock", Box::new(ShopsFake::assert_nothing_stock_adjusted)),
        ("cart", Box::new(ShopsFake::assert_nothing_cart_changed)),
    ];
    for (name, check) in checks {
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(&fake))).is_err();
        assert!(panicked, "{name} should fail");
    }
    Ok(())
}
