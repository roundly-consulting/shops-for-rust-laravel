//! The variant ↔ option value pivot.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("product_variant_option_value", |table| {
            table.id();
            table.foreign_id("product_variant_id").references("product_variants").cascade_on_delete();
            table
                .foreign_id("product_option_value_id")
                .references("product_option_values")
                .cascade_on_delete();
            table.timestamps();
            table
                .unique(["product_variant_id", "product_option_value_id"])
                .name("variant_option_value_unique");
        })
        .await
}
