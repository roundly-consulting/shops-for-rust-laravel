//! Concurrency: the variant row lock (PostgreSQL, MySQL) or the write lock (SQLite) serialises
//! stock moves, so the last unit is never sold twice and no restock is lost; order numbers stay
//! unique under concurrent checkouts.

mod common;

use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use shops_for_rust_laravel::{
    DefaultNumberGenerator, NumberGenerator, Order, PendingOrder, PlaceOrderData, Product, ProductVariant, Shop,
    ShopsError, StockReason, Translations, shops,
};

/// A real database the tasks share (no per-test transaction): a file on SQLite, a database of
/// its own on PostgreSQL.
fn create_shared(name: &str) -> Application {
    let url = if common::on_sqlite() {
        let path = std::env::temp_dir().join(format!("shops-{name}-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        format!("sqlite://{}?mode=rwc&busy_timeout=5000", path.display())
    } else {
        let url = std::env::var("DATABASE_URL").unwrap_or_default();
        match url.rfind('/') {
            Some(slash) => format!("{}/shops_{name}", &url[..slash]),
            None => url,
        }
    };
    common::shared(&[("DATABASE_URL", url.as_str())]).create()
}

fn create_checkouts() -> Application {
    create_shared("checkouts")
}

fn create_restocks() -> Application {
    create_shared("restocks")
}

fn create_numbers() -> Application {
    create_shared("numbers")
}

fn create_snapshot() -> Application {
    create_shared("snapshot")
}

fn create_pairs() -> Application {
    create_shared("pairs")
}

fn create_slugs() -> Application {
    create_shared("slugs")
}

/// Retries while SQLite is too busy to take the write (one writer at a time). PostgreSQL and
/// MySQL never retry: an error there is a failure.
async fn retried<T, F, Fut>(work: F) -> Result<T, ShopsError>
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<T, ShopsError>>,
{
    let mut attempts = 0;
    loop {
        attempts += 1;
        match work().await {
            Err(ShopsError::Framework(_)) if common::on_sqlite() && attempts < 200 => {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            outcome => return outcome,
        }
    }
}

#[laravel::test(app = create_checkouts)]
async fn the_last_units_are_never_sold_twice(app: Application) -> laravel::Result<()> {
    app.command("migrate:fresh --force").await.assert_successful();
    let mug = common::variant("MUG", 500, 3).await?;
    let mut carts = Vec::new();
    for _ in 0..8 {
        let cart = common::cart().await?;
        shops().await?.cart(&cart).add(&mug, 1).await?;
        carts.push(cart);
    }

    let mut tasks = Vec::new();
    for cart in carts {
        tasks.push(laravel::task::spawn(async move {
            retried(|| {
                let cart = cart.clone();
                async move { shops().await?.cart(&cart).checkout(PlaceOrderData::new()).await }
            })
            .await
        }));
    }
    let (mut placed, mut refused) = (Vec::new(), 0);
    for task in tasks {
        match task.await? {
            Ok(order) => placed.push(order.number),
            Err(ShopsError::InsufficientStock { .. }) => refused += 1,
            Err(error) => return Err(error.into()),
        }
    }
    assert_eq!((placed.len(), refused), (3, 5));
    placed.sort();
    placed.dedup();
    assert_eq!(placed.len(), 3, "order numbers are unique");
    let mug = mug.reload().await?;
    assert_eq!((mug.stock, mug.reserved), (3, 3));
    assert_eq!(Order::query().count().await?, 3);
    Ok(())
}

#[laravel::test(app = create_restocks)]
async fn concurrent_restocks_and_sales_are_never_lost(app: Application) -> laravel::Result<()> {
    app.command("migrate:fresh --force").await.assert_successful();
    let mug = common::variant("MUG", 500, 0).await?;
    let mut tasks = Vec::new();
    for round in 0..10 {
        let variant: ProductVariant = mug.clone();
        tasks.push(laravel::task::spawn(async move {
            let (delta, reason) = if round % 2 == 0 {
                (3, StockReason::Received)
            } else {
                (-1, StockReason::Sold)
            };
            retried(|| {
                let variant = variant.clone();
                async move {
                    let api = shops().await?;
                    loop {
                        match api.inventory(&variant).adjust(delta, Some(reason), None, None).await {
                            // A sale that came before any restock is refused, and retried (any engine).
                            Err(ShopsError::InsufficientStock { .. }) => {
                                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                            }
                            other => return other,
                        }
                    }
                }
            })
            .await
        }));
    }
    for task in tasks {
        task.await??;
    }
    // Five restocks of three, five sales of one.
    assert_eq!(mug.reload().await?.stock, 10);
    Ok(())
}

/// MySQL's REPEATABLE READ: a checkout whose snapshot predates another checkout's commit must
/// still see the number that one took, instead of failing on the unique index five times.
#[laravel::test(app = create_snapshot)]
async fn a_number_a_committed_checkout_took_is_skipped(app: Application) -> laravel::Result<()> {
    if common::on_sqlite() {
        // One writer at a time: no snapshot can miss a committed number.
        return Ok(());
    }
    app.command("migrate:fresh --force").await.assert_successful();
    let mug = common::variant("MUG", 500, 5).await?;
    let cart = common::cart().await?;
    shops().await?.cart(&cart).add(&mug, 1).await?;

    let (taken, order) = db::transaction(async |_tx| {
        // The snapshot starts with this read.
        Order::query().count().await?;
        let taken = DefaultNumberGenerator.generate(&PendingOrder::default()).await?;
        // Another checkout takes that number and commits.
        let now = laravel::now().timestamp();
        db::default_connection()?
            .outside_transaction()
            .table("orders")
            .insert(db::values! {
                number: taken.clone(),
                status: "New",
                currency: "EUR",
                price_type: "gross",
                free_shipping: false,
                created_at: now,
                updated_at: now,
            })
            .await?;
        let order = shops().await?.cart(&cart).checkout(PlaceOrderData::new()).await?;
        Ok((taken, order))
    })
    .await?;
    assert_ne!(order.number, taken);
    assert_eq!(Order::query().count().await?, 2);
    Ok(())
}

/// Two checkouts at once: two numbers, no error (no retry hides one here).
#[laravel::test(app = create_numbers)]
async fn two_concurrent_checkouts_get_two_numbers(app: Application) -> laravel::Result<()> {
    if common::on_sqlite() {
        return Ok(());
    }
    app.command("migrate:fresh --force").await.assert_successful();
    for _ in 0..5 {
        let mug = common::variant("MUG", 500, 10).await?;
        let mut tasks = Vec::new();
        for _ in 0..2 {
            let cart = common::cart().await?;
            shops().await?.cart(&cart).add(&mug, 1).await?;
            tasks.push(laravel::task::spawn(async move {
                shops().await?.cart(&cart).checkout(PlaceOrderData::new()).await
            }));
        }
        let mut numbers = Vec::new();
        for task in tasks {
            numbers.push(task.await??.number);
        }
        numbers.dedup();
        assert_eq!(numbers.len(), 2, "two numbers");
    }
    Ok(())
}

/// Two checkouts holding the same two variants in opposite line order: the variant rows are
/// locked in key order, so neither deadlocks.
#[laravel::test(app = create_pairs)]
async fn opposite_line_orders_never_deadlock(app: Application) -> laravel::Result<()> {
    if common::on_sqlite() {
        return Ok(());
    }
    app.command("migrate:fresh --force").await.assert_successful();
    let mug = common::variant("MUG", 500, 100).await?;
    let cup = common::variant("CUP", 300, 100).await?;
    for _ in 0..10 {
        let mut tasks = Vec::new();
        for (first, second) in [(&mug, &cup), (&cup, &mug)] {
            let cart = common::cart().await?;
            shops().await?.cart(&cart).add(first, 1).await?;
            shops().await?.cart(&cart).add(second, 1).await?;
            tasks.push(laravel::task::spawn(async move {
                let api = shops().await?;
                let order = api.cart(&cart).checkout(PlaceOrderData::new()).await?;
                api.order(&order).cancel().await
            }));
        }
        for task in tasks {
            task.await??;
        }
    }
    let (mug, cup) = (mug.reload().await?, cup.reload().await?);
    assert_eq!((mug.stock, mug.reserved, cup.stock, cup.reserved), (100, 0, 100, 0));
    Ok(())
}

/// Two products created at once with one name in one shop: the documented
/// `sluggable_for_rust_laravel::retrying` wrapper gives the second `…-2`.
#[laravel::test(app = create_slugs)]
async fn concurrent_products_with_one_name_both_get_a_slug(app: Application) -> laravel::Result<()> {
    if common::on_sqlite() {
        return Ok(());
    }
    app.command("migrate:fresh --force").await.assert_successful();
    let shop = Shop::factory().create().await?;
    let mut tasks = Vec::new();
    for _ in 0..2 {
        let shop_id = shop.id;
        tasks.push(laravel::task::spawn(async move {
            sluggable_for_rust_laravel::retrying::<Product, _, _, _>(|| async {
                create!(Product {
                    shop_id: Some(shop_id),
                    name: Translations::single("en", "Blue Mug")
                })
                .await
            })
            .await
        }));
    }
    let mut slugs = Vec::new();
    for task in tasks {
        slugs.push(task.await??.slug_in("en").unwrap_or_default());
    }
    slugs.sort();
    assert_eq!(slugs, ["blue-mug", "blue-mug-2"]);
    Ok(())
}
