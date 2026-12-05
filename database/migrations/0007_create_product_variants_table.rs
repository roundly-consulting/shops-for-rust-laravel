//! Variants: the sellable units, with a money price, a tax class and stock.

use laravel::db::AnyTransaction;
use money_for_rust_laravel::{CurrencyColumn, MoneyBlueprint};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("product_variants", |table| {
            table.id();
            table.foreign_id("product_id").references("products").cascade_on_delete();
            table.string("sku");
            table.string("name").nullable();
            // PHP's `money('price', currency: 'currency')`: the amount, then its currency.
            table.money("price", CurrencyColumn::None, false);
            table.currency_code("currency", false);
            table.string("tax_class").default("standard");
            table.boolean("track_stock").default("1");
            table.integer("stock").default("0");
            table.integer("reserved").default("0");
            table.integer("position").default("0");
            table.timestamps();
            table.soft_deletes();
            table.unique(["product_id", "sku"]);
        })
        .await
}
