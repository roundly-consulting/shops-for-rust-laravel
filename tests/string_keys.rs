//! Customers, cart owners and stock references keyed by UUID or ULID (`SHOPS_KEY_TYPE=uuid|ulid`),
//! built with the `uuid-keys` / `ulid-keys` feature:
//! `cargo test --features sqlite,uuid-keys --test string_keys`. The PHP twin's string-keyed
//! `shops.key_type`; the fixture customer is keyed the same way, and the feature is on in credits,
//! addresses and coupons too.

#![cfg(any(feature = "uuid-keys", feature = "ulid-keys"))]

mod common;

use credits_for_rust_laravel::credits_for;
use laravel::db;
use laravel::testing::prelude::*;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use shops_for_rust_laravel::{
    Cart, Order, PlaceOrderData, ReferenceKey, ShopsError, StockAdjustment, StockReason, host_key_type, shops,
};

use common::{cart, eur, r, variant};

fn crediting() -> Application {
    common::create_with(&[("SHOPS_ALLOW_STORE_CREDIT", "true")])
}

fn expected() -> &'static str {
    if host_key_type() == "uuid" { "UUID" } else { "ULID" }
}

#[laravel::test(app = crediting)]
async fn a_string_keyed_customer_checks_out_and_pays_with_store_credit(_app: Application) -> laravel::Result<()> {
    let ada = common::customer("Ada").await?;
    let who = r(&ada);
    assert!(matches!(who.id, RefKey::String(_)));
    credits_for(who.clone())
        .bucket("store_credit")
        .modify(2000, None, None)
        .await?;

    let basket = cart().await?.set_owner(&who).await?;
    assert_eq!(basket.owner_id, Some(ada.id));
    assert_eq!(basket.owner(), Some(who.clone()));
    let mug = variant("MUG", 500, 10).await?;
    shops().await?.cart(&basket).add(&mug, 2).await?;
    let order = shops().await?.cart(&basket).checkout(PlaceOrderData::new()).await?;
    assert_eq!(order.customer_id, Some(ada.id));
    assert_eq!(order.customer(), Some(who.clone()));
    assert_eq!(Order::query().filter(Order::for_customer(&who)).count().await?, 1);

    // The reservation names the shop's own (integer-keyed) order in the string reference column.
    let reserved = StockAdjustment::query().first().await?.expect("a reservation");
    assert_eq!(reserved.reason, StockReason::Reserved);
    assert_eq!(reserved.reference_id, Some(order.id.to_string()));
    assert_eq!(reserved.reference(), Some(order.model_ref()));

    // Store credit reaches the customer through the credits crate, keyed the same way.
    let charged = order.charge().await?;
    assert_eq!(charged.amount, eur(0));
    assert_eq!(order.reload().await?.store_credit_applied()?, Some(eur(1000)));
    assert_eq!(
        credits_for(who.clone()).bucket("store_credit").balance(None).await?,
        1000
    );

    // A host model can be a stock reference too.
    let row = shops().await?.inventory(&mug).receive(3, Some(&who), None).await?;
    assert_eq!(row.reference(), Some(who.clone()));
    let stored: Vec<ReferenceKey> = db::table("stock_adjustments")
        .filter(db::col("reference_type").eq("customer"))
        .pluck("reference_id")
        .await?;
    assert_eq!(stored, vec![ada.id.to_string()]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn keys_this_build_does_not_store_are_refused(_app: Application) -> laravel::Result<()> {
    let ada = common::customer("Ada").await?;
    let id = ada.id.to_string();
    // Upper case is another UUID spelling; a ULID reads in either case, but not mixed.
    let recased = if host_key_type() == "uuid" {
        id.to_uppercase()
    } else {
        // Upper-case the first letter only: fixed positions may hold digits, which leaves the key
        // in one case. A ULID with fewer than two letters can't be mixed; pad it instead.
        let lower = id.to_lowercase();
        let letters: Vec<usize> = lower
            .char_indices()
            .filter(|(_, c)| c.is_ascii_alphabetic())
            .map(|(i, _)| i)
            .collect();
        if letters.len() < 2 {
            format!("{lower} ")
        } else {
            let mut mixed = lower;
            let at = letters[0];
            let upper = mixed[at..=at].to_uppercase();
            mixed.replace_range(at..=at, &upper);
            mixed
        }
    };
    let basket = cart().await?;
    for other in [
        ModelRef::new("customer", 5_i64),
        ModelRef::new("customer", recased.clone()),
        ModelRef::new("customer", format!(" {id}")),
    ] {
        let error = basket.set_owner(&other).await.unwrap_err();
        assert!(matches!(error, ShopsError::UnsupportedKey(_)), "{other:?}: {error:?}");
        assert!(
            error
                .to_string()
                .starts_with(&format!("Only {} model keys", expected())),
            "{error}"
        );
        assert_eq!(Order::query().filter(Order::for_customer(&other)).count().await?, 0);
    }
    assert_eq!(
        Cart::query().filter(db::col("owner_id").is_not_null()).count().await?,
        0
    );

    // A reference is a host key or an integer, each in its canonical spelling only.
    let mug = variant("MUG", 500, 0).await?;
    for other in [ModelRef::new("order", "05"), ModelRef::new("customer", recased)] {
        let error = shops()
            .await?
            .inventory(&mug)
            .receive(1, Some(&other), None)
            .await
            .unwrap_err();
        assert!(matches!(error, ShopsError::UnsupportedKey(_)), "{other:?}: {error:?}");
    }
    assert_eq!(StockAdjustment::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn a_key_type_other_than_the_build_stores_stops_the_boot() {
    for other in [
        "bigint",
        "",
        "int",
        if host_key_type() == "uuid" { "ulid" } else { "uuid" },
    ] {
        let error = common::configure_with(&[("SHOPS_KEY_TYPE", other)])
            .create()
            .boot()
            .await
            .err()
            .map_or_default(|error| error.to_string());
        assert!(error.contains("shops.key_type"), "{other}: {error}");
    }
    // Any case, as PHP reads it.
    let upper = common::configure_with(&[("SHOPS_KEY_TYPE", &host_key_type().to_uppercase())])
        .create()
        .boot()
        .await
        .err()
        .map_or_default(|error| error.to_string());
    assert_eq!(upper, "");
}

#[cfg(feature = "ulid-keys")]
#[laravel::test(app = common::create)]
async fn ulid_customers_are_stored_lower_case_and_read_in_either_case(_app: Application) -> laravel::Result<()> {
    let ada = common::customer("Ada").await?;
    // PHP's `HasUlids` spelling, so rows either twin wrote match on PostgreSQL and SQLite.
    let lower = ada.id.to_string().to_ascii_lowercase();
    let customers: Vec<String> = db::table("customers").select(["id"]).pluck("id").await?;
    assert_eq!(customers, vec![lower.clone()]);
    for spelling in [lower.clone(), lower.to_ascii_uppercase()] {
        let named = ModelRef::new("customer", spelling.as_str());
        let basket = cart().await?.set_owner(&named).await?;
        assert_eq!(basket.owner(), Some(r(&ada)), "{spelling}");
        let owners: Vec<String> = db::table("carts")
            .filter(db::col("id").eq(basket.id))
            .select(["owner_id"])
            .pluck("owner_id")
            .await?;
        assert_eq!(owners, vec![lower.clone()], "{spelling}");
    }
    Ok(())
}
