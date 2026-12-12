//! The stock ledger: one row per adjustment, with an optional reference (the order, a PO).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("stock_adjustments", |table| {
            table.id();
            table.foreign_id("product_variant_id").references("product_variants").cascade_on_delete();
            table.integer("quantity");
            table.string("reason");
            // A reference names a host model (`SHOPS_KEY_TYPE`) or the shop's own integer-keyed
            // order, so with `uuid-keys` / `ulid-keys` it is a string morph that holds both.
            #[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
            table.nullable_morphs("reference");
            #[cfg(any(feature = "uuid-keys", feature = "ulid-keys"))]
            {
                table.string("reference_type").nullable();
                table.string("reference_id").nullable();
                table.index(["reference_type", "reference_id"]);
            }
            table.string("note").nullable();
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
