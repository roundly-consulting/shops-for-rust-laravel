//! Order lines: the snapshot of the cart line, plus the tax rate and label it was taxed at.

use laravel::db::AnyTransaction;
use money_for_rust_laravel::{CurrencyColumn, MoneyBlueprint};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("order_items", |table| {
            table.id();
            table.foreign_id("shop_id").nullable().references("shops").null_on_delete();
            table.foreign_id("order_id").references("orders").cascade_on_delete();
            table.foreign_id("product_id").nullable().references("products").null_on_delete();
            table
                .foreign_id("product_variant_id")
                .nullable()
                .references("product_variants")
                .null_on_delete();
            table.string("name");
            table.string("sku").nullable();
            table.small_integer("quantity").default("1");
            table.money("price", CurrencyColumn::None, false);
            table.currency_code("currency", false);
            table.string("tax_class").default("standard");
            table.integer("tax_rate").unsigned().nullable();
            table.string("tax_label").nullable();
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
