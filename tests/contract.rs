//! The PHP twin's contract fixtures: the tables' schema, and a fixed shop scenario's catalog, tax
//! resolutions, address book, cart, checkout, payments, stock ledger, events, errors and order
//! numbers.

mod common;

use std::sync::{Arc, LazyLock, Mutex};

use coupons_for_rust_laravel::Coupon;
use credits_for_rust_laravel::credits_for;
use laravel::model::create;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::async_trait;
use serde_json::{Map, Value, json};
use shops_for_rust_laravel::events::{
    OrderCanceled, OrderFulfilled, OrderPaid, OrderPlaced, OrderRefunded, OrderStatusChanged, StockAdjusted,
    StockRanLow,
};
use shops_for_rust_laravel::{
    Address, Cart, Category, ConfigTaxResolver, DatabaseTaxResolver, DatabaseVerifiedPurchaseResolver, Order,
    PlaceOrderData, Product, ProductOption, ProductVariant, ShippingMethod, Shop, ShopsError, Status, StockAdjustment,
    StockReason, TaxRate, TaxRateValue, TaxResolver, Translations, VerifiedPurchaseResolver, shops,
};

use common::{eur, money, price_json, r};

#[laravel::test(app = common::create)]
async fn the_schema_matches_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    // The golden is the PHP twin's SQLite schema; the other legs check behaviour only.
    if !common::on_sqlite() {
        return Ok(());
    }
    let tables = &[
        "shops",
        "products",
        "product_categories",
        "category_product",
        "product_options",
        "product_option_values",
        "product_variants",
        "product_variant_option_value",
        "stock_adjustments",
        "carts",
        "cart_items",
        "orders",
        "order_items",
        "tax_rates",
    ];
    let actual = testing_for_rust_laravel::schema::dump(tables).await?;
    // PHP generates the golden on bigint keys. A uuid / ulid build retypes the customer and owner
    // morphs (`uuidMorphs` / `ulidMorphs`) and makes the stock reference a string morph; all three
    // are `varchar` on SQLite.
    let mut expected = testing_for_rust_laravel::goldens::json(common::DIR, "contract/schema.sqlite.json");
    if shops_for_rust_laravel::host_key_type() != "bigint" {
        for (table, name) in [
            ("orders", "customer_id"),
            ("carts", "owner_id"),
            ("stock_adjustments", "reference_id"),
        ] {
            for column in expected[table]["columns"].as_array_mut().into_iter().flatten() {
                if column["name"] == name {
                    column["type"] = Value::from("varchar");
                }
            }
        }
    }
    assert_eq!(actual, expected, "schema differs from the golden");
    Ok(())
}

/// The scenario's carrier: 4.90 to Germany, 9.90 elsewhere.
struct FlatRate;

#[async_trait]
impl ShippingMethod for FlatRate {
    async fn quote(&self, order: &Order, destination: &Address) -> Result<Money, ShopsError> {
        let minor = if destination.country_iso == "DE" { 490 } else { 990 };
        Ok(Money::of_minor(minor, order.money_currency()?)?)
    }

    fn label(&self) -> String {
        "Flat rate".to_owned()
    }
}

static EVENTS: LazyLock<Mutex<Vec<Value>>> = LazyLock::new(Mutex::default);

fn push(value: Value) {
    EVENTS.lock().expect("events").push(value);
}

fn scenario() -> Application {
    common::configure_with(&[
        ("SHOPS_ALLOW_STORE_CREDIT", "true"),
        ("SHOPS_REFUND_TO_STORE_CREDIT", "true"),
        ("SHOPS_LOW_STOCK_THRESHOLD", "2"),
    ])
    .with_services(|app| {
        app.instance_as(Arc::new(FlatRate) as Arc<dyn ShippingMethod>);
    })
    .with_events(|events, _config| {
        events.listen(async |e: laravel::event::Event<StockAdjusted>| {
            push(json!({"event": "StockAdjusted", "sku": e.variant.sku, "quantity": e.adjustment.quantity, "reason": e.adjustment.reason.to_string()}));
            Ok::<(), laravel::Error>(())
        });
        events.listen(async |e: laravel::event::Event<StockRanLow>| {
            push(json!({"event": "StockRanLow", "sku": e.variant.sku, "threshold": e.threshold}));
            Ok::<(), laravel::Error>(())
        });
        events.listen(async |e: laravel::event::Event<OrderPlaced>| {
            let price = e.order.price().await?;
            push(json!({"event": "OrderPlaced", "number": e.order.number, "final": money(&price.final_price()?)}));
            Ok::<(), laravel::Error>(())
        });
        events.listen(async |e: laravel::event::Event<OrderStatusChanged>| {
            push(json!({"event": "OrderStatusChanged", "number": e.order.number, "from": e.from.to_string(), "to": e.to.to_string()}));
            Ok::<(), laravel::Error>(())
        });
        events.listen(async |e: laravel::event::Event<OrderPaid>| {
            push(json!({"event": "OrderPaid", "number": e.order.number}));
            Ok::<(), laravel::Error>(())
        });
        events.listen(async |e: laravel::event::Event<OrderFulfilled>| {
            push(json!({"event": "OrderFulfilled", "number": e.order.number}));
            Ok::<(), laravel::Error>(())
        });
        events.listen(async |e: laravel::event::Event<OrderCanceled>| {
            push(json!({"event": "OrderCanceled", "number": e.order.number}));
            Ok::<(), laravel::Error>(())
        });
        events.listen(async |e: laravel::event::Event<OrderRefunded>| {
            push(json!({"event": "OrderRefunded", "number": e.order.number}));
            Ok::<(), laravel::Error>(())
        });
    })
    .create()
}

fn opt_money(value: Option<&Money>) -> Value {
    value.map_or(Value::Null, money)
}

fn time(at: Option<Timestamp>) -> Value {
    at.map_or(Value::Null, |at| json!(at.strftime("%Y-%m-%d %H:%M:%S").to_string()))
}

async fn order_json(order: &Order) -> laravel::Result<Value> {
    let order = order.reload().await.unwrap_or_else(|_| order.clone());
    let mut items = Vec::new();
    for item in order.items().await? {
        items.push(json!({
            "name": item.name,
            "sku": item.sku,
            "quantity": item.quantity,
            "price": money(&item.price()?),
            "tax_class": item.tax_class,
            "tax_rate": item.tax_rate,
            "tax_label": item.tax_label,
            "in_order_shop": item.shop_id == order.shop_id,
        }));
    }
    Ok(json!({
        "number": order.number,
        "status": order.status.to_string(),
        "currency": order.money_currency()?.code(),
        "price_type": order.price_type.to_string(),
        "customer_type": order.customer_type,
        "coupon_code": order.coupon_code,
        "discount": opt_money(order.discount()?.as_ref()),
        "free_shipping": order.free_shipping,
        "shipping_cost": opt_money(order.shipping_cost()?.as_ref()),
        "store_credit_applied": opt_money(order.store_credit_applied()?.as_ref()),
        "billing_address": serde_json::to_value(&order.billing_address)?,
        "shipping_address": serde_json::to_value(&order.shipping_address)?,
        "note": order.note,
        "in_progress_at": time(order.in_progress_at),
        "paid_at": time(order.paid_at),
        "fulfilled_at": time(order.fulfilled_at),
        "canceled_at": time(order.canceled_at),
        "refunded_at": time(order.refunded_at),
        "items": items,
        "price": price_json(&order.price().await?),
        "gateway_amount": money(&order.gateway_amount().await?),
    }))
}

async fn stock() -> laravel::Result<Value> {
    let mut out = Map::new();
    for variant in ProductVariant::query()
        .filter(ProductVariant::kept())
        .order_by(ProductVariant::sku.asc())
        .order_by(ProductVariant::id.asc())
        .get()
        .await?
    {
        out.insert(
            variant.sku.clone(),
            json!({"stock": variant.stock, "reserved": variant.reserved, "available": variant.available_stock()}),
        );
    }
    Ok(Value::Object(out))
}

async fn ledger() -> laravel::Result<Value> {
    let mut rows = Vec::new();
    for row in StockAdjustment::query()
        .order_by(StockAdjustment::id.asc())
        .get()
        .await?
    {
        let variant = ProductVariant::query()
            .filter(ProductVariant::id.eq(row.product_variant_id))
            .first()
            .await?
            .expect("variant");
        rows.push(json!({
            "sku": variant.sku,
            "quantity": row.quantity,
            "reason": row.reason.to_string(),
            "reference_type": row.reference_type,
            "note": row.note,
        }));
    }
    Ok(Value::Array(rows))
}

fn tax(value: &TaxRateValue) -> Value {
    json!({
        "basis_points": value.basis_points,
        "tax_class": value.tax_class,
        "country": value.country,
        "label": value.label,
    })
}

fn error<T: std::fmt::Debug>(result: Result<T, ShopsError>) -> String {
    result.expect_err("the call fails").to_string()
}

fn translations(pairs: &[(&str, &str)]) -> Translations {
    Translations::from_pairs(pairs.iter().copied())
}

async fn credit_balance(customer: &common::Customer) -> laravel::Result<i64> {
    Ok(credits_for(r(customer)).bucket("store_credit").balance(None).await?)
}

async fn shop_product(product: &Product) -> laravel::Result<Value> {
    let mut variants = product.variants().await?;
    variants.sort_by_key(|variant| variant.id);
    let mut categories = product.categories().await?;
    categories.sort_by_key(|category| category.id);
    Ok(json!({
        "shop": product.shop().await?.and_then(|shop| shop.slug_in("en")),
        "name": product.name.to_value(),
        "slug": product.slug.to_value(),
        // PHP encodes an empty translations array as `[]`.
        "description": product
            .description
            .as_ref()
            .filter(|description| !description.is_empty())
            .map_or_else(|| json!([]), Translations::to_value),
        "name_sk": product.name_in("sk"),
        "name_de": product.name_in("de"),
        "price": money(&product.price().await?),
        "default_variant": product.default_variant().await?.map(|variant| variant.sku),
        "variants": variants.into_iter().map(|variant| variant.sku).collect::<Vec<_>>(),
        "categories": categories.iter().map(|category| category.slug_in("en")).collect::<Vec<_>>(),
    }))
}

fn without_ids(message: &str, ids: &[(i64, &str)]) -> String {
    let mut message = message.to_owned();
    for (id, name) in ids {
        message = message.replace(&format!("[{id}]"), &format!("[{{{name}}}]"));
    }
    message
}

/// The catalog the scenario sells from.
struct World {
    main: Shop,
    outlet: Shop,
    chair_again: Product,
    outlet_chair: Product,
    shirt: Product,
    small: ProductVariant,
    medium: ProductVariant,
    sticker: ProductVariant,
}

type Out = Map<String, Value>;

// Debug builds keep every step's locals in one frame: each step is its own boxed future.
#[allow(clippy::too_many_lines)]
async fn catalog(out: &mut Out) -> laravel::Result<World> {
    // Catalog: translatable names, per-locale slugs (unique per shop), default variants.
    let main = create!(Shop {
        name: translations(&[("en", "Main Store"), ("sk", "Hlavný obchod")])
    })
    .await?;
    let outlet = create!(Shop {
        name: translations(&[("en", "Main Store"), ("sk", "Výpredaj")]),
        currency: Some("EUR".to_owned()),
    })
    .await?;
    let chair = create!(Product {
        shop_id: Some(main.id),
        name: translations(&[("en", "Oak Chair"), ("sk", "Dubová stolička")]),
        description: Some(translations(&[("en", "Solid oak.")])),
    })
    .await?;
    let chair_again = create!(Product {
        shop_id: Some(main.id),
        name: translations(&[("en", "Oak Chair"), ("sk", "Dubová stolička")]),
    })
    .await?;
    let outlet_chair = create!(Product {
        shop_id: Some(outlet.id),
        name: translations(&[("en", "Oak Chair")])
    })
    .await?;
    let shirt = create!(Product {
        shop_id: Some(main.id),
        name: translations(&[("en", "T-Shirt"), ("sk", "Tričko")]),
    })
    .await?;
    let category = create!(Category {
        shop_id: Some(main.id),
        name: translations(&[("en", "Chairs"), ("sk", "Stoličky")]),
    })
    .await?;
    chair.attach_categories(&[category.id]).await?;
    chair_again.attach_categories(&[category.id]).await?;

    let small = create!(ProductVariant {
        product_id: shirt.id,
        sku: "TS-S".to_owned(),
        name: Some("Small".to_owned()),
        price_minor: Decimal::from(1999),
        currency: "EUR".to_owned(),
        stock: 10,
        position: 1,
    })
    .await?;
    let medium = create!(ProductVariant {
        product_id: shirt.id,
        sku: "TS-M".to_owned(),
        price_minor: Decimal::from(2499),
        currency: "EUR".to_owned(),
        tax_class: "reduced".to_owned(),
        stock: 3,
        position: 2,
    })
    .await?;
    let sticker = create!(ProductVariant {
        product_id: chair.id,
        sku: "STICKER".to_owned(),
        name: Some("Sticker".to_owned()),
        price_minor: Decimal::from(150),
        currency: "EUR".to_owned(),
        track_stock: false,
        position: 3,
    })
    .await?;

    let size = create!(ProductOption {
        product_id: shirt.id,
        name: "Size".to_owned()
    })
    .await?;
    let s = size.add_value("S", 1).await?;
    let m = size.add_value("M", 2).await?;
    small.attach_option_values(&[s.id]).await?;
    medium.attach_option_values(&[m.id]).await?;

    let mut shops_out = Vec::new();
    for shop in Shop::query().order_by(Shop::id.asc()).get().await? {
        shops_out.push(json!({
            "name": shop.name.to_value(),
            "slug": shop.slug.to_value(),
            "currency": shop.money_currency()?.code(),
        }));
    }
    let mut products_out = Vec::new();
    for product in Product::query().order_by(Product::id.asc()).get().await? {
        products_out.push(shop_product(&product).await?);
    }
    let mut options = Vec::new();
    for option in shirt.options().await? {
        let values: Vec<String> = option.values().await?.into_iter().map(|value| value.value).collect();
        options.push(json!({"name": option.name, "values": values}));
    }
    let in_stock: Vec<String> = ProductVariant::query()
        .filter(ProductVariant::kept() & ProductVariant::in_stock_condition(4))
        .order_by(ProductVariant::sku.asc())
        .get()
        .await?
        .into_iter()
        .map(|variant| variant.sku)
        .collect();
    out.insert(
        "catalog".to_owned(),
        json!({
            "shops": shops_out,
            "products": products_out,
            "category": {"name": category.name.to_value(), "slug": category.slug.to_value()},
            "variant_for_s": shirt.variant_for(&[s.id]).await?.map(|variant| variant.sku),
            "variant_for_m": shirt.variant_for(&[m.id, m.id]).await?.map(|variant| variant.sku),
            "variant_for_both": shirt.variant_for(&[s.id, m.id]).await?.map(|variant| variant.sku),
            "options": options,
            "in_stock": in_stock,
            "outlet_chair_slug": outlet_chair.slug.to_value(),
        }),
    );
    Ok(World {
        main,
        outlet,
        chair_again,
        outlet_chair,
        shirt,
        small,
        medium,
        sticker,
    })
}

async fn tax_rates(out: &mut Out, world: &World) -> laravel::Result<()> {
    let World { main, outlet, .. } = world;
    // Tax: per-shop database rates with the config floor behind them.
    let rate = |name: &str, class: &str, country: Option<&str>, rate: i64, default: bool, priority: i64| {
        create!(TaxRate {
            shop_id: Some(main.id),
            name: name.to_owned(),
            tax_class: class.to_owned(),
            country: country.map(str::to_owned),
            rate,
            is_default: default,
            priority,
        })
    };
    rate("Standard VAT", "standard", None, 2000, true, 0).await?;
    rate("DE VAT", "standard", Some("de"), 1900, false, 0).await?;
    rate("DE VAT high", "standard", Some("DE"), 2100, false, 5).await?;
    rate("AT VAT", "standard", Some("AT"), 2000, false, 0).await?;
    rate("Reduced", "reduced", None, 700, false, 1).await?;
    rate("Reduced low", "reduced", None, 500, false, 0).await?;
    rate("Books FR", "books", Some("FR"), 550, true, 0).await?;
    let resolver = DatabaseTaxResolver;
    let countries: Vec<Option<String>> = TaxRate::query()
        .order_by(TaxRate::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|rate| rate.country)
        .collect();
    out.insert(
        "tax".to_owned(),
        json!({
            "standard_de": tax(&resolver.rate_for(Some(main), "standard", Some("DE")).await?),
            "standard_de_lower": tax(&resolver.rate_for(Some(main), "standard", Some(" de ")).await?),
            "standard_fr": tax(&resolver.rate_for(Some(main), "standard", Some("FR")).await?),
            "standard_none": tax(&resolver.rate_for(Some(main), "standard", None).await?),
            "reduced_de": tax(&resolver.rate_for(Some(main), "reduced", Some("DE")).await?),
            "books_de": tax(&resolver.rate_for(Some(main), "books", Some("DE")).await?),
            "zero": tax(&resolver.rate_for(Some(main), "zero", Some("DE")).await?),
            "unknown_class": tax(&resolver.rate_for(Some(main), "luxury", Some("DE")).await?),
            "no_shop": tax(&resolver.rate_for(None, "reduced", Some("DE")).await?),
            "outlet": tax(&resolver.rate_for(Some(outlet), "standard", Some("DE")).await?),
            "config_reduced": tax(&ConfigTaxResolver.rate_for(Some(main), "reduced", Some("SK")).await?),
            "stored_countries": countries,
        }),
    );
    Ok(())
}

#[allow(clippy::too_many_lines)]
async fn cart(out: &mut Out, world: &mut World) -> laravel::Result<(common::Customer, Cart)> {
    let api = shops().await?;
    let World {
        main,
        small,
        medium,
        sticker,
        ..
    } = &*world;
    let (main, small, medium, sticker) = (main.clone(), small.clone(), medium.clone(), sticker.clone());
    // Buyer: saved addresses, store credit, coupons.
    let ada = common::customer("Ada").await?;
    addresses_for_rust_laravel::AddressBook::new(r(&ada))
        .new_address()
        .kind("shipping")
        .name("Ada Lovelace")
        .primary(true)
        .city("Berlin")
        .street("1 Hauptstraße")
        .postal_code("10115")
        .country("DE")
        .meta(json!({"company": "Analytical Engines", "phone": "+49 30 1234", "email": ""}))
        .save()
        .await?;
    credits_for(r(&ada))
        .bucket("store_credit")
        .modify(1000, None, None)
        .await?;
    Coupon::factory()
        .percentage(1000)
        .active()
        .code("SAVE10")
        .create()
        .await?;
    Coupon::factory()
        .free_shipping()
        .active()
        .code("SHIPFREE")
        .create()
        .await?;

    let book = api.addresses().defaults(&r(&ada), None).await?;
    let without_copy = api.addresses().defaults(&r(&ada), Some(false)).await?;
    out.insert(
        "address_book".to_owned(),
        json!({
            "billing": serde_json::to_value(&book.billing)?,
            "shipping": serde_json::to_value(&book.shipping)?,
            "without_copy": serde_json::to_value(&without_copy.billing)?,
        }),
    );

    // Cart: snapshots, merged lines, prices with and without a coupon.
    let cart = create!(Cart {
        shop_id: Some(main.id),
        currency: "EUR".to_owned(),
        token: Some("cart-ada".to_owned()),
    })
    .await?;
    let cart = cart.set_owner(&r(&ada)).await?;
    api.cart(&cart).add(&small, 2).await?;
    api.cart(&cart).add(&medium, 1).await?;
    let merged = api.cart(&cart).add(&small, 1).await?;
    let line = api.cart(&cart).add(&sticker, 4).await?;
    api.cart(&cart).update(&line, 2).await?;

    // A later catalog price never reaches the cart line.
    let small = small.set_price(&eur(2999)).await?;

    let mut lines = Vec::new();
    for item in cart.items().await? {
        lines.push(json!({
            "name": item.name,
            "sku": item.sku,
            "quantity": item.quantity,
            "price": money(&item.price()?),
            "tax_class": item.tax_class,
        }));
    }
    let fresh = cart.reload().await?;
    out.insert(
        "cart".to_owned(),
        json!({
            "guest": cart.is_guest(),
            "merged_quantity": merged.quantity,
            "lines": lines,
            "price": price_json(&fresh.price(None).await?),
            "price_save10": price_json(&fresh.price(Some("SAVE10")).await?),
            "price_unknown": price_json(&fresh.price(Some("NOPE")).await?),
            "preview_save10": {
                "discount": money(&api.coupons().preview("SAVE10", &eur(8996)).await?.discount),
                "free_shipping": api.coupons().preview("SHIPFREE", &eur(8996)).await?.free_shipping,
                "found": api.coupons().preview("NOPE", &eur(100)).await?.found,
            },
        }),
    );
    world.small = small;
    Ok((ada, cart))
}

#[allow(clippy::too_many_lines)]
async fn payment(app: &Application, out: &mut Out, ada: &common::Customer, cart: &Cart) -> laravel::Result<Order> {
    let api = shops().await?;
    let (ada, cart) = (ada.clone(), cart.clone());
    // Checkout: order snapshot, stock reservation, coupon redemption, shipping quote.
    let data = PlaceOrderData::from_address_book(r(&ada), None)
        .await?
        .coupon_code("SAVE10")
        .note("Leave at the door");
    let first = api.cart(&cart).checkout(data.clone()).await?;
    let usage = Coupon::query()
        .filter(Coupon::code.eq("SAVE10".to_owned()))
        .first()
        .await?
        .map(|coupon| coupon.usage);
    out.insert(
        "checkout".to_owned(),
        json!({
            "order": order_json(&first).await?,
            "cart_lines_left": cart.items().await?.len(),
            "coupon_usage": usage,
            "stock": stock().await?,
            "double_submit": without_ids(&error(api.cart(&cart).checkout(data.clone()).await), &[(cart.id, "cart")]),
        }),
    );

    // Payment: store credit first, the rest through the gateway; then fulfil and refund.
    let result = api.order(&first).charge().await?;
    out.insert(
        "charge".to_owned(),
        json!({
            "result": {
                "successful": result.successful,
                "amount": money(&result.amount),
                "reference": result.reference,
                "message": result.message,
            },
            "order": order_json(&first).await?,
            "credit_balance": credit_balance(&ada).await?,
            "second_charge": error(api.order(&first).charge().await),
            "apply_twice": error(api.order(&first.reload().await?).apply_store_credit(None).await),
        }),
    );

    app.travel(SignedDuration::from_hours(1));
    api.order(&first).fulfil().await?;
    out.insert(
        "fulfil".to_owned(),
        json!({"order": order_json(&first).await?, "stock": stock().await?}),
    );

    app.travel(SignedDuration::from_hours(1));
    first.refund().await?;
    out.insert(
        "refund".to_owned(),
        json!({
            "order": order_json(&first).await?,
            "stock": stock().await?,
            "credit_balance": credit_balance(&ada).await?,
            "illegal": error(api.order(&first).transition(Status::Paid).await),
        }),
    );
    Ok(first)
}

#[allow(clippy::too_many_lines)]
async fn guest_and_credit(out: &mut Out, world: &World, ada: &common::Customer) -> laravel::Result<Order> {
    let api = shops().await?;
    let World {
        main, medium, sticker, ..
    } = world;
    // A guest order with a free-shipping coupon, canceled: its reservation comes back.
    let guest = create!(Cart {
        shop_id: Some(main.id),
        currency: "EUR".to_owned(),
        token: Some("cart-guest".to_owned()),
        coupon_code: Some("SHIPFREE".to_owned()),
    })
    .await?;
    api.cart(&guest).add(medium, 2).await?;
    let address = Address::new("Grace Hopper", "7 Rue de la Paix", "Paris", "75002", "FR").email("grace@example.test");
    let second = api
        .cart(&guest)
        .checkout(PlaceOrderData::new().shipping(address.clone()).billing(address.clone()))
        .await?;
    out.insert(
        "guest".to_owned(),
        json!({"order": order_json(&second).await?, "stock": stock().await?}),
    );
    second.mark_in_progress().await?;
    second.cancel().await?;
    out.insert(
        "canceled".to_owned(),
        json!({"order": order_json(&second).await?, "stock": stock().await?}),
    );

    // A chosen shipping cost and partial store credit, returned when the order is canceled.
    credits_for(r(ada))
        .bucket("store_credit")
        .modify(500, None, None)
        .await?;
    let third = create!(Cart {
        shop_id: Some(main.id),
        currency: "EUR".to_owned()
    })
    .await?;
    let third = third.set_owner(&r(ada)).await?;
    api.cart(&third).add(sticker, 3).await?;
    let placed = api
        .cart(&third)
        .checkout(PlaceOrderData::new().shipping(address.clone()).shipping_cost(eur(250)))
        .await?;
    let remaining = api
        .order(&placed.reload().await?)
        .apply_store_credit(Some(&eur(300)))
        .await?;
    out.insert(
        "credit_order".to_owned(),
        json!({
            "order": order_json(&placed).await?,
            "remaining": money(&remaining),
            "credit_balance": credit_balance(ada).await?,
        }),
    );
    placed.reload().await?.cancel().await?;
    out.insert(
        "credit_order_canceled".to_owned(),
        json!({
            "order": order_json(&placed).await?,
            "credit_balance": credit_balance(ada).await?,
        }),
    );

    // A refund returns the store credit applied to the order and grants only the gateway's share
    // on top (store-credit refunds on), so the buyer gets the total back once; a retry returns none.
    credits_for(r(ada))
        .bucket("store_credit")
        .modify(400, None, None)
        .await?;
    let fourth = create!(Cart {
        shop_id: Some(main.id),
        currency: "EUR".to_owned()
    })
    .await?;
    let fourth = fourth.set_owner(&r(ada)).await?;
    api.cart(&fourth).add(sticker, 2).await?;
    let refundable = api
        .cart(&fourth)
        .checkout(PlaceOrderData::new().shipping(address.clone()).shipping_cost(eur(250)))
        .await?;
    api.order(&refundable.reload().await?)
        .apply_store_credit(Some(&eur(300)))
        .await?;
    let charged = api.order(&refundable.reload().await?).charge().await?;
    let paid_balance = credit_balance(ada).await?;
    refundable.reload().await?.refund().await?;
    out.insert(
        "credit_order_refunded".to_owned(),
        json!({
            "charged": money(&charged.amount),
            "paid_balance": paid_balance,
            "order": order_json(&refundable).await?,
            "credit_balance": credit_balance(ada).await?,
            "retry": error(refundable.reload().await?.refund().await),
            "retried_balance": credit_balance(ada).await?,
        }),
    );
    Ok(second)
}

#[allow(clippy::too_many_lines)]
async fn inventory_and_errors(
    out: &mut Out,
    world: &World,
    ada: &common::Customer,
    cart: &Cart,
    first: &Order,
    second: &Order,
) -> laravel::Result<()> {
    let api = shops().await?;
    let World {
        chair_again,
        outlet_chair,
        shirt,
        small,
        medium,
        sticker,
        ..
    } = world;
    // Inventory: deliveries, returns, corrections and the ledger.
    api.inventory(&small.reload().await?)
        .receive(5, None, Some("PO-1"))
        .await?;
    api.inventory(&medium.reload().await?)
        .returned(1, Some(&first.model_ref()), Some("RMA-1"))
        .await?;
    api.inventory(&medium.reload().await?)
        .adjust(-2, None, None, Some("Shrinkage"))
        .await?;
    out.insert(
        "inventory".to_owned(),
        json!({
            "stock": stock().await?,
            "ledger": ledger().await?,
            "available": api.inventory(&small.reload().await?).available().await?,
            "in_stock_99": api.inventory(&small.reload().await?).in_stock(99).await?,
            "untracked_in_stock": api.inventory(&sticker.reload().await?).in_stock(1000).await?,
        }),
    );

    // Verified purchases: a paid and fulfilled order containing the product.
    let verifier = DatabaseVerifiedPurchaseResolver;
    out.insert(
        "verified".to_owned(),
        json!({
            "shirt": verifier.verified(&r(ada), shirt).await?,
            "outlet_chair": verifier.verified(&r(ada), outlet_chair).await?,
        }),
    );

    // Error messages.
    let other = create!(Cart {
        currency: "EUR".to_owned()
    })
    .await?;
    let other_line = api.cart(&other).add(sticker, 1).await?;
    let usd = create!(ProductVariant {
        product_id: chair_again.id,
        sku: "USD-1".to_owned(),
        price_minor: Decimal::from(100),
        currency: "USD".to_owned(),
    })
    .await?;
    let negative_shipping = async {
        let cart = create!(Cart {
            currency: "EUR".to_owned()
        })
        .await?;
        api.cart(&cart).add(sticker, 1).await?;
        api.cart(&cart)
            .checkout(PlaceOrderData::new().shipping_cost(eur(-50)))
            .await
    };
    let negative_shipping = error(negative_shipping.await);
    let oversell_checkout = async {
        let cart = create!(Cart {
            currency: "EUR".to_owned()
        })
        .await?;
        api.cart(&cart).add(&medium.reload().await?, 30).await?;
        api.cart(&cart).checkout(PlaceOrderData::new()).await
    };
    let oversell_checkout = error(oversell_checkout.await);
    out.insert(
        "errors".to_owned(),
        json!({
            "foreign_line": without_ids(
                &error(api.cart(cart).update(&other_line, 2).await),
                &[(other_line.id, "line"), (cart.id, "cart")],
            ),
            "empty_cart": without_ids(&error(api.cart(cart).checkout(PlaceOrderData::new()).await), &[(cart.id, "cart")]),
            "currency_mismatch": error(api.cart(cart).add(&usd, 1).await),
            "quantity_zero": error(api.cart(cart).add(small, 0).await),
            "quantity_too_large": error(api.cart(cart).add(small, 40_000).await),
            "quantity_negative_update": error(api.cart(&other).update(&other_line, -1).await),
            "oversell": error(api.inventory(&medium.reload().await?).adjust(-50, None, None, None).await),
            "zero_delta": error(api.inventory(&medium.reload().await?).adjust(0, None, None, None).await),
            "wrong_sign": error(api.inventory(&medium.reload().await?).receive(-1, None, None).await),
            "wrong_sign_sold": error(
                api.inventory(&medium.reload().await?).adjust(3, Some(StockReason::Sold), None, None).await
            ),
            "not_on_order": error(api.inventory(&sticker.reload().await?).returned(1, Some(&second.model_ref()), None).await),
            "negative_shipping": negative_shipping,
            "oversell_checkout": oversell_checkout,
        }),
    );
    Ok(())
}

// The scenario mirrors the PHP twin's fixture test step for step.
#[laravel::test(app = scenario)]
async fn the_scenario_matches_the_php_twin(app: Application) -> laravel::Result<()> {
    app.travel_to("2026-03-15T10:00:00Z".parse::<Timestamp>()?);
    let mut out = Map::new();
    let mut world = Box::pin(catalog(&mut out)).await?;
    Box::pin(tax_rates(&mut out, &world)).await?;
    let (ada, cart) = Box::pin(cart(&mut out, &mut world)).await?;
    let first = Box::pin(payment(&app, &mut out, &ada, &cart)).await?;
    let second = Box::pin(guest_and_credit(&mut out, &world, &ada)).await?;
    Box::pin(inventory_and_errors(&mut out, &world, &ada, &cart, &first, &second)).await?;

    out.insert(
        "events".to_owned(),
        Value::Array(EVENTS.lock().expect("events").clone()),
    );
    let numbers: Vec<String> = Order::query()
        .order_by(Order::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|order| order.number)
        .collect();
    out.insert("numbers".to_owned(), json!(numbers));

    common::assert_golden("contract/scenario.json", &Value::Object(out));
    Ok(())
}
