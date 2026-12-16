//! The product ↔ category pivot.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("category_product", |table| {
            table.id();
            table.foreign_id("product_id").references("products").cascade_on_delete();
            table.foreign_id("category_id").references("product_categories").cascade_on_delete();
            table.timestamps();
        })
        .await
}
