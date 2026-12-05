//! Product options (Size, Colour).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("product_options", |table| {
            table.id();
            table.foreign_id("product_id").references("products").cascade_on_delete();
            table.string("name");
            table.integer("position").default("0");
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
