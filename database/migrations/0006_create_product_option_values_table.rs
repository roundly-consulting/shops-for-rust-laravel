//! Option values (S, M, Red).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("product_option_values", |table| {
            table.id();
            table.foreign_id("product_option_id").references("product_options").cascade_on_delete();
            table.string("value");
            table.integer("position").default("0");
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
