//! Order numbers: the generator contract and the bundled yearly sequence.

use laravel::db::col;
use laravel::time::civil;
use package_toolkit_for_rust_laravel::async_trait;

use crate::error::ShopsError;
use crate::models::Order;

/// The order a number is generated for (its insert is pending).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct PendingOrder {
    /// Its shop.
    pub shop_id: Option<i64>,
}

/// Gives a new order its human-readable number. Bind your own as `Arc<dyn NumberGenerator>` in
/// `with_services`. A generated number that loses an insert race to another checkout is asked
/// for again (five times at most).
#[async_trait]
pub trait NumberGenerator: Send + Sync {
    /// The number for `order`.
    async fn generate(&self, order: &PendingOrder) -> Result<String, ShopsError>;
}

/// `yy` + a six-digit yearly sequence (`26000001`): this year's orders (trashed ones included)
/// plus one, skipping taken numbers (the default binding). On PostgreSQL and MySQL it also reads
/// the committed rows beside the caller's transaction, so a checkout whose snapshot is older than
/// another checkout's commit still sees the number that one took.
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultNumberGenerator;

#[async_trait]
impl NumberGenerator for DefaultNumberGenerator {
    async fn generate(&self, _order: &PendingOrder) -> Result<String, ShopsError> {
        // This year in the application's time zone, as PHP's `whereYear('created_at', now()->year)`.
        let now = laravel::now();
        let year = now.year();
        let zone = now.time_zone().clone();
        let start = civil::Date::new(year, 1, 1)
            .and_then(|date| date.to_zoned_datetime(zone.clone()))
            .map_err(|error| ShopsError::Framework(laravel::Error::from(error)))?
            .timestamp();
        let end = civil::Date::new(year.saturating_add(1), 1, 1)
            .and_then(|date| date.to_zoned_datetime(zone))
            .map_or(laravel::time::Timestamp::MAX, |date| date.timestamp());
        let window = Order::created_at.ge(Some(start)) & Order::created_at.lt(Some(end));
        let committed = committed_orders()?;
        let mut count = Order::query().filter(window.clone()).count().await?;
        if let Some(committed) = &committed {
            count = count.max(committed.clone().filter(window).count().await?);
        }
        let mut sequence = i64::try_from(count).unwrap_or(i64::MAX - 1) + 1;
        loop {
            let number = format!("{:02}{sequence:06}", year.rem_euclid(100));
            let taken = Order::query().filter(Order::number.eq(number.clone())).exists().await?
                || match &committed {
                    Some(committed) => {
                        committed
                            .clone()
                            .filter(col("number").eq(number.clone()))
                            .exists()
                            .await?
                    }
                    None => false,
                };
            if !taken {
                return Ok(number);
            }
            sequence += 1;
        }
    }
}

/// The orders table as committed right now, read beside the caller's transaction (none on
/// SQLite, which allows one writer at a time). Under MySQL's REPEATABLE READ a checkout's own
/// reads keep the snapshot of its first read, so they miss a number another checkout committed
/// since; without this probe the retry would generate that number again and fail on the unique
/// index every time. The generator takes a number free in both views.
fn committed_orders() -> Result<Option<laravel::db::Builder>, ShopsError> {
    let connection = laravel::db::default_connection()?;
    if connection.driver() == laravel::db::Driver::Sqlite {
        return Ok(None);
    }
    Ok(Some(
        connection.outside_transaction().table("orders").use_write_connection(),
    ))
}
