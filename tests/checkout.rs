//! Checkout: the order snapshot, refusals that write nothing, coupons, the buyer, shipping and
//! currency.

mod common;

use std::sync::Arc;

use coupons_for_rust_laravel::Coupon;
use laravel::model::create;
use laravel::testing::prelude::*;
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::async_trait;
use shops_for_rust_laravel::{
    Address, Cart, CartItem, Order, PlaceOrderData, ProductVariant, ShippingMethod, ShopsError, Status, shops,
};

use common::{berlin, cart, eur, r, variant};

#[laravel::test(app = common::create)]
async fn it_places_an_order_from_a_cart(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 10).await?;
    let cart = cart().await?;
    shops().await?.cart(&cart).add(&mug, 2).await?;
    let order = shops()
        .await?
        .cart(&cart)
        .checkout(PlaceOrderData::new().shipping(berlin()).note("Ring twice"))
        .await?;

    assert_eq!(order.status, Status::New);
    assert_eq!(order.currency, "EUR");
    assert_eq!(order.note.as_deref(), Some("Ring twice"));
    assert_eq!(order.shipping_address, Some(berlin()));
    // Billing is stored as given (the address book copies shipping, not checkout).
    assert_eq!(order.billing_address, None);
    assert_eq!(order.shipping_cost()?, Some(eur(0)));
    assert!(!order.has_customer());
    let items = order.items().await?;
    assert_eq!(items.len(), 1);
    assert_eq!((items[0].quantity, items[0].product_id), (2, Some(mug.product_id)));
    assert_eq!(items[0].order().await?.map(|owner| owner.id), Some(order.id));
    assert_eq!(items[0].variant().await?.map(|variant| variant.id), Some(mug.id));
    assert!(cart.items().await?.is_empty());
    assert_eq!(mug.reload().await?.reserved, 2);
    assert_eq!(
        Order::find_by_number(&order.number).await?.map(|found| found.id),
        Some(order.id)
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_places_an_order_with_no_addresses(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let cart = cart().await?;
    shops()
        .await?
        .cart(&cart)
        .add(&variant("MUG", 500, 10).await?, 1)
        .await?;
    let order = shops().await?.cart(&cart).checkout(PlaceOrderData::default()).await?;
    assert!(order.billing_address.is_none() && order.shipping_address.is_none());
    assert_eq!(order.shipping_cost()?, None);
    assert_eq!(order.price().await?.final_price()?, eur(500));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_charges_the_cart_price_not_a_later_catalog_price(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 10).await?;
    let cart = cart().await?;
    shops().await?.cart(&cart).add(&mug, 1).await?;
    mug.set_price(&eur(900)).await?;
    let order = shops().await?.cart(&cart).checkout(PlaceOrderData::new()).await?;
    assert_eq!(order.items().await?[0].price()?, eur(500));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_double_submit_places_one_order(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let cart = cart().await?;
    shops()
        .await?
        .cart(&cart)
        .add(&variant("MUG", 500, 10).await?, 1)
        .await?;
    shops().await?.cart(&cart).checkout(PlaceOrderData::new()).await?;
    let error = shops()
        .await?
        .cart(&cart)
        .checkout(PlaceOrderData::new())
        .await
        .expect_err("empty");
    assert!(matches!(error, ShopsError::CheckoutRefused { cart_item: None, .. }));
    assert_eq!(Order::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_refuses_a_line_whose_variant_was_removed(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 10).await?;
    let gone = variant("GONE", 100, 10).await?;
    let cart = cart().await?;
    shops().await?.cart(&cart).add(&mug, 1).await?;
    let line = shops().await?.cart(&cart).add(&gone, 1).await?;
    let trashed = gone.trash().await?;

    let error = shops()
        .await?
        .cart(&cart)
        .checkout(PlaceOrderData::new())
        .await
        .expect_err("refused");
    assert_eq!(
        error.to_string(),
        format!(
            "Cart line [{}] (GONE) is no longer available: its variant was removed.",
            line.id
        )
    );
    assert!(matches!(error, ShopsError::CheckoutRefused { cart_item: Some(id), .. } if id == line.id));
    assert_eq!(cart.items().await?.len(), 2);
    assert_eq!(Order::query().count().await?, 0);
    assert_eq!(mug.reload().await?.reserved, 0);

    // A line without a variant at all is refused the same way.
    let orphan = create!(CartItem {
        cart_id: cart.id,
        name: "Orphan".to_owned(),
        price_minor: laravel::numeric::Decimal::from(100),
        currency: "EUR".to_owned(),
    })
    .await?;
    trashed.restore().await?;
    let error = shops()
        .await?
        .cart(&cart)
        .checkout(PlaceOrderData::new())
        .await
        .expect_err("refused");
    assert!(
        error.to_string().contains(&format!("[{}] (Orphan)", orphan.id)),
        "{error}"
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_rolls_back_on_oversell(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 1).await?;
    let cart = cart().await?;
    shops().await?.cart(&cart).add(&mug, 2).await?;
    let error = shops()
        .await?
        .cart(&cart)
        .checkout(PlaceOrderData::new())
        .await
        .expect_err("oversold");
    assert!(matches!(
        error,
        ShopsError::InsufficientStock {
            requested: 2,
            available: 1,
            ..
        }
    ));
    assert_eq!(cart.items().await?.len(), 1);
    assert_eq!(Order::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_redeems_a_coupon_for_the_buyer_and_copies_the_owner(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::customer("Ada").await?;
    let coupon = Coupon::factory()
        .percentage(1000)
        .active()
        .code("SAVE10")
        .create()
        .await?;
    let cart = cart().await?.set_owner(&r(&ada)).await?;
    shops()
        .await?
        .cart(&cart)
        .add(&variant("MUG", 1000, 10).await?, 1)
        .await?;
    let order = shops()
        .await?
        .cart(&cart)
        .checkout(PlaceOrderData::new().coupon_code("SAVE10"))
        .await?;
    assert_eq!(order.coupon_id, Some(coupon.id));
    assert_eq!(order.discount()?, Some(eur(100)));
    assert_eq!(order.customer(), Some(r(&ada)));
    assert_eq!(order.coupon().await?.map(|found| found.id), Some(coupon.id));
    assert_eq!(Order::query().filter(Order::for_customer(&r(&ada))).count().await?, 1);
    let coupon = Coupon::query()
        .filter(Coupon::id.eq(coupon.id))
        .first()
        .await?
        .expect("coupon");
    assert_eq!(coupon.usage, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_skips_an_unknown_or_spent_coupon(app: Application) -> laravel::Result<()> {
    let _ = &app;
    Coupon::factory()
        .percentage(1000)
        .expired()
        .code("OLD")
        .create()
        .await?;
    for code in ["NOPE", "OLD"] {
        let cart = cart().await?;
        shops()
            .await?
            .cart(&cart)
            .add(&variant(code, 1000, 10).await?, 1)
            .await?;
        let order = shops()
            .await?
            .cart(&cart)
            .checkout(PlaceOrderData::new().coupon_code(code))
            .await?;
        assert_eq!((order.coupon_id, order.discount()?), (None, None), "{code}");
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_snapshots_the_cart_currency(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let product = create!(shops_for_rust_laravel::Product {
        name: shops_for_rust_laravel::Translations::single("en", "Hat")
    })
    .await?;
    let hat = create!(ProductVariant {
        product_id: product.id,
        sku: "HAT".to_owned(),
        price_minor: laravel::numeric::Decimal::from(300),
        currency: "USD".to_owned(),
        stock: 3,
    })
    .await?;
    let cart = create!(Cart {
        currency: "USD".to_owned()
    })
    .await?;
    shops().await?.cart(&cart).add(&hat, 1).await?;
    let order = shops().await?.cart(&cart).checkout(PlaceOrderData::new()).await?;
    assert_eq!(order.currency, "USD");
    assert_eq!(order.price().await?.final_price()?, Money::of_minor(300, "USD")?);
    Ok(())
}

struct Courier;

#[async_trait]
impl ShippingMethod for Courier {
    async fn quote(&self, order: &shops_for_rust_laravel::Order, to: &Address) -> Result<Money, ShopsError> {
        let minor = if to.country_iso == "DE" { 490 } else { -1 };
        Ok(Money::of_minor(minor, order.money_currency()?)?)
    }

    fn label(&self) -> String {
        "Courier".to_owned()
    }
}

fn with_courier() -> Application {
    common::configure()
        .with_services(|app| {
            app.instance_as(Arc::new(Courier) as Arc<dyn ShippingMethod>);
        })
        .create()
}

#[laravel::test(app = with_courier)]
async fn it_snapshots_a_quote_or_the_chosen_cost(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 10).await?;
    let quoted = cart().await?;
    shops().await?.cart(&quoted).add(&mug, 1).await?;
    let order = shops()
        .await?
        .cart(&quoted)
        .checkout(PlaceOrderData::new().shipping(berlin()))
        .await?;
    assert_eq!(order.shipping_cost()?, Some(eur(490)));
    assert_eq!(shops().await?.order(&order).quote_shipping(&berlin()).await?, eur(490));
    assert_eq!(shops().await?.quote_shipping(&order, &berlin()).await?, eur(490));

    let chosen = cart().await?;
    shops().await?.cart(&chosen).add(&mug, 1).await?;
    let order = shops()
        .await?
        .cart(&chosen)
        .checkout(PlaceOrderData::new().shipping(berlin()).shipping_cost(eur(250)))
        .await?;
    assert_eq!(order.shipping_cost()?, Some(eur(250)));

    // A carrier's negative quote is refused like a negative chosen cost.
    let abroad = cart().await?;
    shops().await?.cart(&abroad).add(&mug, 1).await?;
    let paris = Address::new("Grace", "7 Rue", "Paris", "75002", "FR");
    let error = shops()
        .await?
        .cart(&abroad)
        .checkout(PlaceOrderData::new().shipping(paris))
        .await
        .expect_err("refused");
    assert_eq!(error.to_string(), "A shipping cost cannot be negative, got -0.01 EUR.");

    // A cost in another currency is refused.
    let error = shops()
        .await?
        .cart(&abroad)
        .checkout(PlaceOrderData::new().shipping_cost(Money::of_minor(100, "USD")?))
        .await
        .expect_err("refused");
    assert!(error.money().is_some(), "{error:?}");
    Ok(())
}
