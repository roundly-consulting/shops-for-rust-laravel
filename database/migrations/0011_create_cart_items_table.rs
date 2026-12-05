//! Cart lines: the variant snapshot (name, sku, price, tax class) and the quantity.

use laravel::db::AnyTransaction;
use money_for_rust_laravel::{CurrencyColumn, MoneyBlueprint};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("cart_items", |table| {
            table.id();
            table.foreign_id("cart_id").references("carts").cascade_on_delete();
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
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
