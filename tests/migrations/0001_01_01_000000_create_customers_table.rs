//! The host fixture: `customers`, the buyers of the PHP contract scenario.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("customers", |table| {
            #[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
            table.id();
            #[cfg(feature = "uuid-keys")]
            table.uuid("id").primary();
            #[cfg(feature = "ulid-keys")]
            table.ulid("id").primary();
            table.string("name").nullable();
            table.timestamps();
        })
        .await
}
