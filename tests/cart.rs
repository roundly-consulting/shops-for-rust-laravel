//! Cart actions: adding (merged lines, snapshots, currency), updating, removing and clearing.

mod common;

use laravel::model::create;
use laravel::testing::prelude::*;
use shops_for_rust_laravel::{Cart, CartItem, ShopsError, shops};

use common::{cart, eur, variant};

#[laravel::test(app = common::create)]
async fn it_adds_a_line_with_the_variant_snapshot(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 10).await?;
    let cart = cart().await?;
    let line = shops().await?.cart(&cart).add(&mug, 2).await?;
    assert_eq!(
        (line.quantity, line.sku.as_deref(), line.name.as_str()),
        (2, Some("MUG"), "MUG")
    );
    assert_eq!(line.price()?, eur(500));
    assert_eq!(line.cart().await?.map(|owner| owner.id), Some(cart.id));
    assert_eq!(line.variant().await?.map(|variant| variant.id), Some(mug.id));
    assert_eq!(cart.subtotal().await?, eur(1000));
    assert_eq!(shops().await?.cart(&cart).subtotal().await?, eur(1000));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_merges_a_repeated_variant_into_one_line(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 10).await?;
    let cart = cart().await?;
    shops().await?.cart(&cart).add(&mug, 1).await?;
    let merged = shops().await?.cart(&cart).add(&mug, 2).await?;
    assert_eq!(merged.quantity, 3);
    assert_eq!(cart.items().await?.len(), 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_refuses_a_variant_priced_in_another_currency(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 10).await?;
    let cart = create!(Cart {
        currency: "USD".to_owned()
    })
    .await?;
    let error = shops().await?.cart(&cart).add(&mug, 1).await.expect_err("refused");
    assert!(error.money().is_some(), "{error:?}");
    assert!(cart.items().await?.is_empty());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_updates_and_removes_lines(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 10).await?;
    let cart = cart().await?;
    let line = shops().await?.cart(&cart).add(&mug, 1).await?;
    let updated = shops().await?.cart(&cart).update(&line, 4).await?.expect("kept");
    assert_eq!(updated.quantity, 4);

    // Zero removes the line.
    assert!(shops().await?.cart(&cart).update(&line, 0).await?.is_none());
    assert!(cart.items().await?.is_empty());
    let trashed = CartItem::query()
        .filter(CartItem::id.eq(line.id))
        .first()
        .await?
        .expect("row");
    assert!(trashed.deleted_at.is_some());

    let again = shops().await?.cart(&cart).add(&mug, 1).await?;
    shops().await?.cart(&cart).remove(&again).await?;
    assert!(cart.items().await?.is_empty());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_refuses_to_touch_a_line_of_another_cart(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 10).await?;
    let (mine, theirs) = (cart().await?, cart().await?);
    let line = shops().await?.cart(&theirs).add(&mug, 1).await?;
    let expected = format!("Cart line [{}] does not belong to cart [{}].", line.id, mine.id);
    for error in [
        shops().await?.cart(&mine).update(&line, 2).await.expect_err("refused"),
        shops().await?.cart(&mine).remove(&line).await.expect_err("refused"),
    ] {
        assert!(matches!(error, ShopsError::ForeignItem(_)));
        assert_eq!(error.to_string(), expected);
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_validates_quantities(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mug = variant("MUG", 500, 10).await?;
    let cart = cart().await?;
    for (quantity, message) in [
        (0, "A quantity must be at least 1, got 0."),
        (-2, "A quantity must be at least 1, got -2."),
        (32_768, "A quantity must be at most 32767, got 32768."),
    ] {
        let error = shops()
            .await?
            .cart(&cart)
            .add(&mug, quantity)
            .await
            .expect_err("refused");
        assert_eq!(error.to_string(), message);
    }
    let line = shops().await?.cart(&cart).add(&mug, 32_767).await?;
    assert_eq!(line.quantity, 32_767);
    assert!(shops().await?.cart(&cart).update(&line, 40_000).await.is_err());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_clears_the_cart(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let cart = cart().await?;
    shops().await?.cart(&cart).add(&variant("A", 100, 5).await?, 1).await?;
    shops().await?.cart(&cart).add(&variant("B", 200, 5).await?, 1).await?;
    let cleared = shops().await?.cart(&cart).clear().await?;
    assert_eq!(cleared.id, cart.id);
    assert!(cart.items().await?.is_empty());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_cart_knows_its_owner_and_coupon(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::customer("Ada").await?;
    let cart = cart().await?;
    assert!(cart.is_guest());
    assert!(cart.owner().is_none());
    let cart = cart.set_owner(&common::r(&ada)).await?;
    assert!(!cart.is_guest());
    assert_eq!(cart.owner(), Some(common::r(&ada)));
    let cart = cart.set_coupon_code(Some("SAVE")).await?;
    assert_eq!(cart.coupon_code.as_deref(), Some("SAVE"));
    let cart = cart.trash().await?;
    assert!(
        Cart::query()
            .filter(Cart::kept() & Cart::id.eq(cart.id))
            .first()
            .await?
            .is_none()
    );
    Ok(())
}

#[test]
fn quantities_normalize_like_the_php_twin() {
    use shops_for_rust_laravel::quantity::{assert_valid, normalize};
    assert_eq!(normalize("05").expect("valid"), 5);
    assert!(normalize("1.5").is_err());
    assert!(normalize("").is_err());
    assert_eq!(assert_valid(1).expect("valid"), 1);
}
