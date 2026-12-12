//! Orders: the number, status, currency and price-type snapshots, the discount, shipping and
//! store-credit snapshots, the addresses and the status timestamps.

use laravel::db::AnyTransaction;
use money_for_rust_laravel::{CurrencyColumn, MoneyBlueprint};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("orders", |table| {
            table.id();
            table.foreign_id("shop_id").nullable().references("shops").null_on_delete();
            table.big_integer("coupon_id").unsigned().nullable().index();
            // `SHOPS_KEY_TYPE`: the `uuid-keys` / `ulid-keys` feature picks the key column.
            #[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
            table.nullable_morphs("customer");
            #[cfg(feature = "uuid-keys")]
            table.nullable_uuid_morphs("customer");
            #[cfg(feature = "ulid-keys")]
            table.nullable_ulid_morphs("customer");
            table.string("number");
            table.string("status").default("New");
            table.currency_code("currency", false);
            table.string("price_type");
            // The money columns share the order's currency column above.
            table.money("store_credit_applied", CurrencyColumn::None, true);
            table.money("discount", CurrencyColumn::None, true);
            table.boolean("free_shipping").default("0");
            table.string("coupon_code").nullable();
            table.money("shipping_cost", CurrencyColumn::None, true);
            table.jsonb("billing_address").nullable();
            table.jsonb("shipping_address").nullable();
            table.string("payment").nullable();
            table.string("shipping").nullable();
            table.timestamp("in_progress_at").nullable();
            table.timestamp("paid_at").nullable();
            table.timestamp("fulfilled_at").nullable();
            table.timestamp("canceled_at").nullable();
            table.timestamp("refunded_at").nullable();
            table.text("note").nullable();
            table.timestamps();
            table.soft_deletes();
            // Globally unique: orders are found by number alone.
            table.unique(["number"]);
        })
        .await
}
