//! The host fixture: `customers`, the buyers of the PHP contract scenario.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("customers", |table| {
            table.id();
            table.string("name").nullable();
            table.timestamps();
        })
        .await
}
