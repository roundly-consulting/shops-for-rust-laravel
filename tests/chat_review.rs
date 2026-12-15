//! claude.ai chat review fixes: overlapping scoped shops, a trashed bound shop, store credit for
//! a guest order, and returns against a trashed order.

mod common;

use std::time::Duration;

use laravel::model::create;
use laravel::testing::prelude::*;
use shops_for_rust_laravel::{
    CurrentShop, Order, PlaceOrderData, Product, Shop, ShopsError, StockReason, Translations, shops,
};

use common::variant;

fn en(value: &str) -> Translations {
    Translations::single("en", value)
}

#[laravel::test(app = common::create)]
async fn overlapping_scoped_shops_each_see_their_own(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let a = Shop::factory().create().await?;
    let b = Shop::factory().create().await?;
    let (first, second) = tokio::join!(
        CurrentShop::run(&a, async {
            tokio::time::sleep(Duration::from_millis(5)).await;
            create!(Product { name: en("A") }).await
        }),
        CurrentShop::run(&b, async {
            tokio::time::sleep(Duration::from_millis(40)).await;
            create!(Product { name: en("B") }).await
        }),
    );
    assert_eq!(first?.shop_id, Some(a.id));
    assert_eq!(second?.shop_id, Some(b.id));
    assert_eq!(CurrentShop::id().await, None);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_trashed_shop_bound_by_id_is_not_current(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let shop = Shop::factory().currency("USD").create().await?;
    shop.trash().await?;
    CurrentShop::set_id(shop.id).await;
    let order = create!(Order {
        note: Some("Guest".to_owned())
    })
    .await?;
    assert_eq!(order.currency, "EUR");
    assert_eq!(order.shop_id, None);
    assert_eq!(CurrentShop::id().await, None);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn store_credit_for_a_guest_order_names_the_order(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let order = Order::factory().create().await?;
    let error = shops()
        .await?
        .apply_store_credit(&order, None)
        .await
        .expect_err("a guest order");
    assert!(
        matches!(&error, ShopsError::StoreCreditNoBuyer { number } if *number == order.number),
        "{error}"
    );
    assert_eq!(laravel::Error::from(error).status().as_u16(), 422);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_return_against_a_trashed_order_checks_its_lines(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 5).await?;
    let cart = common::cart().await?;
    shops().await?.cart(&cart).add(&mug, 1).await?;
    let order = shops().await?.cart(&cart).checkout(PlaceOrderData::new()).await?;
    let order = order.trash().await?;
    let row = shops().await?.inventory(&mug).returned_from(1, &order, None).await?;
    assert_eq!(row.reason, StockReason::Returned);

    let gone = shops_for_rust_laravel::ModelRef::new("order", order.id + 1000);
    let error = shops()
        .await?
        .inventory(&mug)
        .returned(1, Some(&gone), None)
        .await
        .expect_err("no such order");
    assert!(
        matches!(error, ShopsError::NotFound { model: "order", key } if key == order.id + 1000),
        "{error}"
    );
    Ok(())
}
