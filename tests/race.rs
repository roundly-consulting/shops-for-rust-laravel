//! Concurrency: the variant row lock (PostgreSQL, MySQL) or the write lock (SQLite) serialises
//! stock moves, so the last unit is never sold twice and no restock is lost; order numbers stay
//! unique under concurrent checkouts.

mod common;

use laravel::testing::prelude::*;
use shops_for_rust_laravel::{Order, PlaceOrderData, ProductVariant, ShopsError, StockReason, shops};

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

/// Retries while SQLite is too busy to take the write.
async fn retried<T, F, Fut>(work: F) -> Result<T, ShopsError>
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<T, ShopsError>>,
{
    let mut attempts = 0;
    loop {
        attempts += 1;
        match work().await {
            Err(ShopsError::Framework(_)) if attempts < 200 => {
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
                    let row = api.inventory(&variant).adjust(delta, Some(reason), None, None).await;
                    match row {
                        // A sale that came before any restock is refused, and retried.
                        Err(ShopsError::InsufficientStock { .. }) => {
                            Err(ShopsError::Framework(laravel::Error::msg("wait")))
                        }
                        other => other,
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
