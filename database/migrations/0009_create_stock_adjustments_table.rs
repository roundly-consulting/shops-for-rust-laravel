//! The stock ledger: one row per adjustment, with an optional reference (the order, a PO).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("stock_adjustments", |table| {
            table.id();
            table.foreign_id("product_variant_id").references("product_variants").cascade_on_delete();
            table.integer("quantity");
            table.string("reason");
            table.nullable_morphs("reference");
            table.string("note").nullable();
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
