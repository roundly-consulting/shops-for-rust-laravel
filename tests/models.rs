//! Every model's factory and states, relations, soft deletes, and the reference parsing of host
//! keys.

// Integer customer keys: string-key builds run `string_keys.rs`.
#![cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]

mod common;

use laravel::testing::prelude::*;
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use shops_for_rust_laravel::{
    Cart, CartItem, Category, Order, OrderItem, PriceType, Product, ProductOption, ProductOptionValue, ProductVariant,
    Shop, ShopsError, Status, StockAdjustment, StockReason, TaxRate, shops,
};

use common::eur;

#[laravel::test(app = common::create)]
async fn every_factory_builds_a_valid_row(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let shop = Shop::factory().create().await?;
    assert_eq!(shop.money_currency()?.code(), "EUR");
    assert_eq!(
        Product::factory().for_shop(shop.id).create().await?.shop_id,
        Some(shop.id)
    );
    assert_eq!(
        Category::factory().for_shop(shop.id).create().await?.shop_id,
        Some(shop.id)
    );
    let cart = Cart::factory().for_shop(shop.id).create().await?;
    assert_eq!((cart.shop_id, cart.currency.as_str()), (Some(shop.id), "EUR"));
    assert_eq!(Cart::query().filter(Cart::for_shop(shop.id)).count().await?, 1);
    assert_eq!(cart.money_currency()?.code(), "EUR");

    let item = CartItem::factory().create().await?;
    assert!(item.quantity >= 1);
    assert!(item.cart().await?.is_some());
    assert!(item.variant().await?.is_none());
    let item = item.trash().await?;
    assert_eq!(CartItem::query().filter(CartItem::kept()).count().await?, 0);
    item.restore().await?;
    assert_eq!(CartItem::query().filter(CartItem::kept()).count().await?, 1);

    let option = ProductOption::factory().create().await?;
    assert!(option.product().await?.is_some());
    assert_eq!(ProductOption::query().filter(ProductOption::kept()).count().await?, 1);
    assert_eq!(
        ProductOption::query()
            .filter(ProductOption::only_trashed())
            .count()
            .await?,
        0
    );
    let value = ProductOptionValue::factory().create().await?;
    assert!(value.option().await?.is_some());
    assert!(value.variants().await?.is_empty());
    let value = value.trash().await?;
    assert_eq!(
        ProductOptionValue::query()
            .filter(ProductOptionValue::only_trashed())
            .count()
            .await?,
        1
    );
    value.restore().await?;
    assert_eq!(
        ProductOptionValue::query()
            .filter(ProductOptionValue::kept())
            .count()
            .await?,
        1
    );

    let variant = ProductVariant::factory().with_stock(4).create().await?;
    assert_eq!(variant.stock, 4);
    assert!(variant.track_stock);
    assert_eq!(variant.model_ref().kind, "product_variant");

    let adjustment = StockAdjustment::factory().create().await?;
    assert!(adjustment.variant().await?.is_some());
    assert!(adjustment.reference().is_none());
    let adjustment = adjustment.trash().await?;
    assert_eq!(
        StockAdjustment::query().filter(StockAdjustment::kept()).count().await?,
        0
    );
    adjustment.restore().await?;

    let rate = TaxRate::factory().create().await?;
    assert!(rate.shop().await?.is_none());
    assert_eq!(rate.to_value().tax_class, "standard");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn order_factories_cover_every_status(app: Application) -> laravel::Result<()> {
    let _ = &app;
    for (order, status, stamped) in [
        (Order::factory().in_progress().create().await?, Status::InProgress, true),
        (Order::factory().paid().create().await?, Status::Paid, true),
        (Order::factory().fulfilled().create().await?, Status::Fulfilled, true),
        (Order::factory().canceled().create().await?, Status::Canceled, true),
        (
            Order::factory().with_status(Status::Refunded).create().await?,
            Status::Refunded,
            false,
        ),
    ] {
        assert_eq!(order.status, status);
        if stamped {
            let stamp = match status {
                Status::InProgress => order.in_progress_at,
                Status::Paid => order.paid_at,
                Status::Fulfilled => order.fulfilled_at,
                _ => order.canceled_at,
            };
            assert!(stamp.is_some(), "{status}");
        }
    }
    let shop = Shop::factory().create().await?;
    let discounted = Order::factory()
        .with_discount(250, "EUR", true, Some("TAKE"))
        .for_shop(shop.id)
        .create()
        .await?;
    assert_eq!(discounted.discount()?, Some(eur(250)));
    assert!(discounted.free_shipping);
    assert_eq!(discounted.coupon_code.as_deref(), Some("TAKE"));
    assert_eq!(discounted.shop().await?.map(|found| found.id), Some(shop.id));
    assert_eq!(Order::query().filter(Order::for_shop(shop.id)).count().await?, 1);
    assert!(discounted.coupon().await?.is_none());
    assert_eq!(discounted.price_type, PriceType::Gross);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn order_lines_snapshot_their_price_and_rate(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let order = Order::factory().create().await?;
    let line = OrderItem::factory()
        .with_usd_price(1234)
        .state({
            let id = order.id;
            move |item, _| item.order_id(id)
        })
        .create()
        .await?;
    assert_eq!(line.price()?, Money::of_minor(1234, "USD")?);
    assert_eq!(line.order().await?.map(|found| found.id), Some(order.id));
    assert!(line.variant().await?.is_none());
    // The line takes its order's shop.
    assert_eq!(line.shop_id, order.shop_id);
    let line = line.trash().await?;
    assert!(order.items().await?.is_empty());
    assert_eq!(OrderItem::query().filter(OrderItem::kept()).count().await?, 0);
    line.restore().await?;
    assert_eq!(order.items().await?.len(), 1);

    let rate = order.tax_rate_for("reduced").await?;
    assert_eq!(rate.tax_class, "reduced");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_restored_order_is_kept_again(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let order = Order::factory().create().await?.trash().await?;
    let order = order.restore().await?;
    assert!(!order.trashed());
    assert_eq!(
        Order::find_by_number(&order.number).await?.map(|found| found.id),
        Some(order.id)
    );
    let cart = Cart::factory().create().await?.trash().await?;
    assert!(cart.restore().await?.deleted_at.is_none());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn host_keys_must_be_integers(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = common::variant("MUG", 500, 5).await?;
    let api = shops().await?;
    // A canonical numeric string key ("5") is the integer 5.
    let numeric = ModelRef::new("order", RefKey::String("5".to_owned()));
    let row = api
        .inventory(&mug)
        .adjust(1, Some(StockReason::Manual), Some(&numeric), None)
        .await?;
    assert_eq!(row.reference_id, Some(5));
    // A non-canonical one ("05", " 5", "+5") would alias key 5: refused.
    for alias in ["05", " 5", "+5", "5 "] {
        let padded = ModelRef::new("order", RefKey::String(alias.to_owned()));
        let error = api
            .inventory(&mug)
            .adjust(1, Some(StockReason::Manual), Some(&padded), None)
            .await
            .expect_err("refused");
        assert!(matches!(error, ShopsError::UnsupportedKey(_)), "{alias}");
    }
    let text = ModelRef::new("order", RefKey::String("abc".to_owned()));
    let error = api
        .inventory(&mug)
        .adjust(1, Some(StockReason::Manual), Some(&text), None)
        .await
        .expect_err("refused");
    assert!(matches!(error, ShopsError::UnsupportedKey(_)));
    assert_eq!(
        error.to_string(),
        "Only integer model keys are supported, [order#abc] given."
    );
    let cart = Cart::factory().create().await?;
    assert!(cart.set_owner(&text).await.is_err());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn product_factory_prices_or_replaces_the_default_variant(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let priced = Product::factory().with_price(1250, "USD").create().await?;
    let variants = priced.variants().await?;
    assert_eq!(variants.len(), 1);
    assert_eq!(variants[0].price()?, Money::of_minor(1250, "USD")?);

    let replaced = Product::factory()
        .with_variant(ProductVariant::factory().with_eur_price(700).with_stock(3))
        .create()
        .await?;
    let variants = replaced.variants().await?;
    assert_eq!(variants.len(), 1, "the default variant is replaced");
    assert_eq!((variants[0].price()?, variants[0].stock), (eur(700), 3));
    assert_eq!(
        Product::query().count().await?,
        2,
        "the variant joins the product, never a new one"
    );

    assert!(Product::factory().with_price(100, "XXX").create().await.is_err());
    Ok(())
}
