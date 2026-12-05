//! Per-shop tax rates in basis points, by class and optional country.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("tax_rates", |table| {
            table.id();
            table.foreign_id("shop_id").nullable().references("shops").cascade_on_delete();
            table.string("name");
            table.string("tax_class").default("standard");
            table.string("country").length(2).nullable().index();
            table.integer("rate").unsigned();
            table.boolean("is_default").default("0");
            table.integer("priority").unsigned().default("0");
            table.timestamps();
            table.index(["shop_id", "tax_class", "country"]);
        })
        .await
}
