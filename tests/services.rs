//! The swappable services' defaults, the pricing builder without an application, discount
//! previews and the error type's wrapping.

mod common;

use coupons_for_rust_laravel::Coupon;
use laravel::testing::prelude::*;
use money_for_rust_laravel::{Currency, Money};
use shops_for_rust_laravel::{
    Address, CouponPackageDiscountResolver, DiscountResolver, DiscountResult, FreeShippingMethod, Order, Price,
    PriceLine, PriceType, ShippingMethod, ShopsError, TaxRateValue, shops,
};

use common::eur;

#[tokio::test]
async fn prices_resolve_through_the_config_floor_outside_an_application() {
    let price = Price::new(
        vec![PriceLine::new(eur(1200), 2).expect("line").tax_class("standard")],
        eur(300),
        PriceType::Gross,
    )
    .free_shipping(true)
    .country(Some("DE".to_owned()))
    .shop(None)
    .resolve()
    .await
    .expect("price");
    assert_eq!(price.lines().len(), 1);
    assert_eq!(price.rates()[0].basis_points, 2000);
    assert_eq!(price.price_type(), PriceType::Gross);
    assert_eq!(price.shipping(), &eur(300));
    assert!(price.is_free_shipping());
    assert_eq!(price.currency().code(), "EUR");
    assert_eq!(price.shipping_cost().expect("shipping"), eur(0));
    assert_eq!(price.final_price().expect("final"), eur(2400));
    assert_eq!(price.net_price().expect("net"), eur(2000));
    assert_eq!(price.tax_price().expect("tax"), eur(400));
}

#[test]
fn tax_rate_values_read_like_the_php_twin() {
    let zero = TaxRateValue::zero("zero");
    assert!(zero.is_zero());
    let value = TaxRateValue::new(1950, "standard").labelled("Odd");
    assert_eq!(value.label.as_deref(), Some("Odd"));
    assert_eq!(
        value.percentage().expect("percentage").basis_points().expect("bp"),
        1950
    );
    assert!(value.to_tax_rate().is_ok());
}

#[laravel::test(app = common::create)]
async fn the_free_shipping_method_quotes_zero(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let order = Order::factory().create().await?;
    assert_eq!(FreeShippingMethod.quote(&order, &common::berlin()).await?, eur(0));
    assert_eq!(FreeShippingMethod.label(), "Free shipping");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn coupons_preview_without_redeeming(app: Application) -> laravel::Result<()> {
    let _ = &app;
    Coupon::factory()
        .percentage(2500)
        .active()
        .code("QUARTER")
        .create()
        .await?;
    Coupon::factory().free_shipping().active().code("SHIP").create().await?;
    let preview = shops().await?.preview_coupon("QUARTER", &eur(1000)).await?;
    assert_eq!(preview.discount, eur(250));
    assert!(preview.found && preview.has_discount() && preview.source.is_some());
    assert_eq!(preview.code.as_deref(), Some("QUARTER"));
    let ship = CouponPackageDiscountResolver.resolve("SHIP", &eur(1000)).await?;
    assert!(ship.free_shipping && !ship.has_discount());
    let missing = shops().await?.coupons().preview("NONE", &eur(1000)).await?;
    assert!(!missing.found);
    let none = DiscountResult::none(&Currency::of("EUR")?, Some("X"))?;
    assert_eq!(
        (none.discount, none.code.as_deref(), none.found),
        (eur(0), Some("X"), false)
    );
    let usage = Coupon::query()
        .filter(Coupon::code.eq("QUARTER".to_owned()))
        .first()
        .await?
        .map(|coupon| coupon.usage);
    assert_eq!(usage, Some(0));
    Ok(())
}

#[test]
fn errors_wrap_their_sources() {
    let money = ShopsError::from(
        Money::of_minor(1, "EUR")
            .expect("eur")
            .add(&Money::of_minor(1, "USD").expect("usd"))
            .expect_err("mismatch"),
    );
    assert!(money.money().is_some());
    let lifted = ShopsError::lift(laravel::Error::from(ShopsError::not_positive(0)));
    assert!(matches!(lifted, ShopsError::InvalidQuantity(_)));
    let framework = ShopsError::lift(laravel::Error::msg("boom"));
    assert!(matches!(framework, ShopsError::Framework(_)));
    assert!(framework.money().is_none());
    let coupons = ShopsError::from(coupons_for_rust_laravel::CouponsError::CodeTaken { code: "X".to_owned() });
    assert!(matches!(coupons, ShopsError::Package(_)));
    let address = Address::new("A", "B", "C", "D", "SK").company("Co").phone("1");
    assert_eq!(
        (address.company.as_deref(), address.phone.as_deref()),
        (Some("Co"), Some("1"))
    );
}

#[laravel::test(app = common::create)]
async fn the_address_book_maps_saved_addresses(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::customer("Ada").await?;
    let book = shops().await?;
    let empty = book.addresses().defaults(&common::r(&ada), None).await?;
    assert!(empty.billing.is_none() && empty.shipping.is_none());
    addresses_for_rust_laravel::AddressBook::new(common::r(&ada))
        .new_address()
        .kind("billing")
        .name("Ada")
        .primary(true)
        .city("Bratislava")
        .street("Hlavná 1")
        .postal_code("81101")
        .country("SK")
        .save()
        .await?;
    let found = book.addresses().defaults(&common::r(&ada), Some(true)).await?;
    assert_eq!(
        found.billing.as_ref().map(|address| address.city.as_str()),
        Some("Bratislava")
    );
    assert!(found.shipping.is_none());
    let data = shops_for_rust_laravel::PlaceOrderData::from_address_book(common::r(&ada), None).await?;
    assert_eq!(data.customer, Some(common::r(&ada)));
    Ok(())
}
