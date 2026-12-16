//! The charge record on an order: when the gateway took the money and its reference, written
//! before the order moves to `Paid`, so a retried charge never charges the card twice.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("orders", |table| {
            table.timestamp("charged_at").nullable();
            table.string("payment_reference").nullable();
        })
        .await
}
