//! The README's usage example, run as written.

mod common;

use laravel::model::create;
use laravel::testing::prelude::*;
use money_for_rust_laravel::Money;
use shops_for_rust_laravel::{Address, Cart, PlaceOrderData, Product, Status, Translations, shops};

#[laravel::test(app = common::create)]
async fn the_readme_example_works(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let product = create!(Product {
        name: Translations::single("en", "Sparkling Water")
    })
    .await?;
    let variant = product.default_variant().await?.expect("every product has one");
    let variant = variant.set_price(&Money::of_minor(199, "EUR")?).await?;

    let shop = shops().await?;
    shop.inventory(&variant)
        .receive(50, None, Some("Opening stock"))
        .await?;

    let cart = create!(Cart {
        currency: "EUR".to_owned()
    })
    .await?;
    shop.cart(&cart).add(&variant, 2).await?;
    let total = shop.cart(&cart).price(None).await?.final_price()?;
    assert_eq!(total.to_string(), "3.98 EUR");

    let address = Address::new("Ada Lovelace", "1 Analytical Way", "London", "EC1A 1AA", "GB");
    let order = shop
        .cart(&cart)
        .checkout(PlaceOrderData::new().shipping(address))
        .await?;
    assert!(cart.items().await?.is_empty());
    assert_eq!(variant.reload().await?.reserved, 2);

    assert!(shop.order(&order).charge().await?.successful);
    let order = shop.order(&order).fulfil().await?;
    assert_eq!(order.status, Status::Fulfilled);
    let variant = variant.reload().await?;
    assert_eq!((variant.stock, variant.reserved), (48, 0));
    Ok(())
}
