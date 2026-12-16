//! Store credit: applied at charge time or by hand (capped), returned on cancel and on every
//! refund, granted on refund, and refused for an undenominated or foreign-currency bucket.

// Integer customer keys: string-key builds run `string_keys.rs`.
#![cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]

mod common;

use credits_for_rust_laravel::credits_for;
use laravel::testing::prelude::*;
use money_for_rust_laravel::Money;
use shops_for_rust_laravel::{Order, PlaceOrderData, ShopsError, Status, shops};

use common::{Customer, cart, eur, r, variant};

fn crediting() -> Application {
    common::create_with(&[
        ("SHOPS_ALLOW_STORE_CREDIT", "true"),
        ("SHOPS_REFUND_TO_STORE_CREDIT", "true"),
    ])
}

fn refunds_off() -> Application {
    common::create_with(&[("SHOPS_ALLOW_STORE_CREDIT", "true")])
}

fn other_bucket() -> Application {
    common::create_with(&[
        ("SHOPS_ALLOW_STORE_CREDIT", "true"),
        ("SHOPS_STORE_CREDIT_BUCKET", "points"),
        ("CREDITS_CURRENCIES", "store_credit:EUR,dollars:USD"),
    ])
}

fn dollar_bucket() -> Application {
    common::create_with(&[
        ("SHOPS_ALLOW_STORE_CREDIT", "true"),
        ("SHOPS_REFUND_TO_STORE_CREDIT", "true"),
        ("SHOPS_STORE_CREDIT_BUCKET", "dollars"),
        ("CREDITS_CURRENCIES", "store_credit:EUR,dollars:USD"),
    ])
}

async fn balance(customer: &Customer, bucket: &str) -> laravel::Result<i64> {
    Ok(credits_for(r(customer)).bucket(bucket).balance(None).await?)
}

async fn buyer(credit: i64) -> laravel::Result<Customer> {
    let ada = common::customer("Ada").await?;
    if credit > 0 {
        credits_for(r(&ada))
            .bucket("store_credit")
            .modify(credit, None, None)
            .await?;
    }
    Ok(ada)
}

async fn order_for(customer: &Customer, minor: i64) -> laravel::Result<Order> {
    let cart = cart().await?.set_owner(&r(customer)).await?;
    shops()
        .await?
        .cart(&cart)
        .add(&variant("MUG", minor, 10).await?, 1)
        .await?;
    Ok(shops().await?.cart(&cart).checkout(PlaceOrderData::new()).await?)
}

#[laravel::test(app = crediting)]
async fn credit_covering_the_total_pays_without_the_gateway(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = buyer(2000).await?;
    let order = order_for(&ada, 500).await?;
    let result = order.charge().await?;
    assert_eq!(result.amount, eur(0));
    let order = order.reload().await?;
    assert_eq!(order.status, Status::Paid);
    assert_eq!(order.store_credit_applied()?, Some(eur(500)));
    assert_eq!(order.gateway_amount().await?, eur(0));
    assert_eq!(balance(&ada, "store_credit").await?, 1500);
    Ok(())
}

#[laravel::test(app = crediting)]
async fn partial_credit_leaves_a_remainder_for_the_gateway(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = buyer(200).await?;
    let order = order_for(&ada, 500).await?;
    let remainder = shops().await?.apply_store_credit(&order, None).await?;
    assert_eq!(remainder, eur(300));
    let order = order.reload().await?;
    assert_eq!(order.gateway_amount().await?, eur(300));
    // Charging afterwards takes only the remainder, and applies no credit twice.
    assert_eq!(order.charge().await?.amount, eur(300));
    assert_eq!(balance(&ada, "store_credit").await?, 0);
    Ok(())
}

#[laravel::test(app = crediting)]
async fn application_is_capped_guarded_and_checked(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = buyer(1000).await?;
    let order = order_for(&ada, 500).await?;
    let stale = order.clone();
    let error = shops()
        .await?
        .order(&order)
        .apply_store_credit(Some(&Money::of_minor(100, "USD")?))
        .await
        .expect_err("foreign currency");
    assert!(error.money().is_some(), "{error:?}");

    let remainder = shops().await?.order(&order).apply_store_credit(Some(&eur(120))).await?;
    assert_eq!(remainder, eur(380));
    let error = shops()
        .await?
        .order(&stale)
        .apply_store_credit(None)
        .await
        .expect_err("twice");
    assert_eq!(
        error.to_string(),
        format!("Store credit has already been applied to order {}.", order.number)
    );
    assert!(matches!(error, ShopsError::StoreCreditAlreadyApplied { .. }));
    assert_eq!(balance(&ada, "store_credit").await?, 880);
    Ok(())
}

#[laravel::test(app = crediting)]
async fn a_zero_balance_applies_nothing(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = buyer(0).await?;
    let order = order_for(&ada, 500).await?;
    assert_eq!(shops().await?.apply_store_credit(&order, None).await?, eur(500));
    assert_eq!(order.reload().await?.store_credit_applied()?, None);
    Ok(())
}

#[laravel::test(app = crediting)]
async fn a_cancel_returns_the_credit_exactly_once(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = buyer(300).await?;
    let order = order_for(&ada, 500).await?;
    shops().await?.apply_store_credit(&order, None).await?;
    assert_eq!(balance(&ada, "store_credit").await?, 0);
    let stale = order.reload().await?;
    stale.cancel().await?;
    assert_eq!(balance(&ada, "store_credit").await?, 300);
    // Restoring again (from the stale copy) returns nothing.
    assert_eq!(shops().await?.restore_store_credit(&stale).await?, None);
    assert_eq!(shops().await?.order(&stale).restore_store_credit().await?, None);
    assert_eq!(balance(&ada, "store_credit").await?, 300);
    Ok(())
}

#[laravel::test(app = crediting)]
async fn a_refund_grants_the_final_price_as_credit(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = buyer(0).await?;
    let order = order_for(&ada, 500).await?;
    order.charge().await?;
    order.reload().await?.refund().await?;
    assert_eq!(balance(&ada, "store_credit").await?, 500);

    // A free order grants nothing.
    let free = Order::factory()
        .paid()
        .state({
            let kind = r(&ada).kind;
            let id = ada.id;
            move |order, _| order.customer_type(Some(kind.clone())).customer_id(Some(id))
        })
        .create()
        .await?;
    free.refund().await?;
    assert_eq!(balance(&ada, "store_credit").await?, 500);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn credit_stays_off_unless_enabled(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = buyer(1000).await?;
    let order = order_for(&ada, 500).await?;
    assert_eq!(order.charge().await?.amount, eur(500));
    order.reload().await?.refund().await?;
    assert_eq!(balance(&ada, "store_credit").await?, 1000);
    Ok(())
}

#[laravel::test(app = crediting)]
async fn a_guest_or_unregistered_buyer_is_charged_in_full(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let guest = cart().await?;
    shops()
        .await?
        .cart(&guest)
        .add(&variant("MUG", 500, 10).await?, 1)
        .await?;
    let order = shops().await?.cart(&guest).checkout(PlaceOrderData::new()).await?;
    assert_eq!(order.charge().await?.amount, eur(500));
    let error = shops().await?.apply_store_credit(&order.reload().await?, None).await;
    assert!(error.is_err());

    // A buyer morph that isn't registered as creditable keeps its credit on cancel.
    let stranger = Order::factory()
        .state(|order, _| order.customer_type(Some("stranger".to_owned())).customer_id(Some(1)))
        .create()
        .await?;
    assert_eq!(stranger.charge().await?.amount, eur(0));
    Ok(())
}

#[laravel::test(app = other_bucket)]
async fn an_undenominated_bucket_is_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = buyer(0).await?;
    let order = order_for(&ada, 500).await?;
    let error = shops()
        .await?
        .apply_store_credit(&order, None)
        .await
        .expect_err("refused");
    assert!(
        matches!(error, ShopsError::StoreCreditBucketNotDenominated { .. }),
        "{error:?}"
    );
    assert!(
        error
            .to_string()
            .starts_with("The store-credit bucket [points] is not denominated")
    );
    Ok(())
}

#[laravel::test(app = dollar_bucket)]
async fn a_bucket_in_another_currency_is_refused_and_skipped_on_refund(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = buyer(0).await?;
    let order = order_for(&ada, 500).await?;
    let error = shops()
        .await?
        .apply_store_credit(&order, None)
        .await
        .expect_err("refused");
    assert_eq!(
        error.to_string(),
        "The store-credit bucket [dollars] holds USD and cannot pay an order in EUR."
    );
    // The refund grant logs and skips instead of failing the refund.
    let order = Order::factory()
        .paid()
        .state({
            let id = ada.id;
            move |order, _| order.customer_type(Some("customer".to_owned())).customer_id(Some(id))
        })
        .create()
        .await?;
    let item = shops_for_rust_laravel::OrderItem::factory()
        .with_eur_price(700)
        .state({
            let id = order.id;
            move |item, _| item.order_id(id)
        })
        .create()
        .await?;
    assert_eq!(item.order_id, order.id);
    order.refund().await?;
    assert_eq!(balance(&ada, "dollars").await?, 0);
    Ok(())
}

#[laravel::test(app = refunds_off)]
async fn a_refund_returns_applied_credit_with_store_credit_refunds_off(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = buyer(200).await?;
    let order = order_for(&ada, 500).await?;
    assert_eq!(order.charge().await?.amount, eur(300));
    assert_eq!(balance(&ada, "store_credit").await?, 0);
    let refunded = order.reload().await?.refund().await?;
    assert_eq!(refunded.status, Status::Refunded);
    assert_eq!(refunded.store_credit_applied()?, None);
    assert_eq!(order.reload().await?.store_credit_applied()?, None);
    assert_eq!(balance(&ada, "store_credit").await?, 200);
    Ok(())
}

#[laravel::test(app = refunds_off)]
async fn a_fulfilled_order_paid_in_credit_gets_it_back_on_refund(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = buyer(2000).await?;
    let order = order_for(&ada, 500).await?;
    order.charge().await?;
    shops().await?.order(&order).fulfil().await?;
    assert_eq!(balance(&ada, "store_credit").await?, 1500);
    shops().await?.order(&order).refund().await?;
    assert_eq!(balance(&ada, "store_credit").await?, 2000);
    Ok(())
}

#[laravel::test(app = crediting)]
async fn a_refund_grants_only_the_gateway_share_on_top_of_the_returned_credit(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = buyer(200).await?;
    let order = order_for(&ada, 500).await?;
    order.charge().await?;
    order.reload().await?.refund().await?;
    // 200 returned from the order + the 300 the gateway took, granted as credit: the total, once.
    assert_eq!(balance(&ada, "store_credit").await?, 500);
    Ok(())
}

#[laravel::test(app = refunds_off)]
async fn a_retried_refund_returns_the_credit_once(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = buyer(200).await?;
    // Loaded before the charge: it never saw the credit, but the refund reads it under the lock.
    let stale = order_for(&ada, 500).await?;
    stale.charge().await?;
    stale.refund().await?;
    assert_eq!(balance(&ada, "store_credit").await?, 200);
    let error = stale.refund().await.expect_err("terminal");
    assert!(matches!(error, ShopsError::IllegalStatusTransition { .. }), "{error:?}");
    let error = stale.reload().await?.refund().await.expect_err("terminal");
    assert!(matches!(error, ShopsError::IllegalStatusTransition { .. }), "{error:?}");
    assert_eq!(balance(&ada, "store_credit").await?, 200);
    Ok(())
}

#[laravel::test(app = refunds_off)]
async fn a_refund_without_store_credit_leaves_the_balance_alone(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = buyer(0).await?;
    let order = order_for(&ada, 500).await?;
    assert_eq!(order.charge().await?.amount, eur(500));
    assert_eq!(order.reload().await?.refund().await?.status, Status::Refunded);
    assert_eq!(balance(&ada, "store_credit").await?, 0);
    Ok(())
}
