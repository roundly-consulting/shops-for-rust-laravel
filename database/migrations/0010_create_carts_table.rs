//! Carts: an optional owner, a guest token, the currency and a coupon code.

use laravel::db::AnyTransaction;
use money_for_rust_laravel::{MoneyBlueprint};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("carts", |table| {
            table.id();
            table.foreign_id("shop_id").nullable().references("shops").null_on_delete();
            // `SHOPS_KEY_TYPE`: the `uuid-keys` / `ulid-keys` feature picks the key column.
            #[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
            table.nullable_morphs("owner");
            #[cfg(feature = "uuid-keys")]
            table.nullable_uuid_morphs("owner");
            #[cfg(feature = "ulid-keys")]
            table.nullable_ulid_morphs("owner");
            table.string("token").nullable().unique();
            table.currency_code("currency", false);
            table.string("coupon_code").nullable();
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
