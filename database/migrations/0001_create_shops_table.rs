//! Shops: the tenant, with a translatable name, one unique slug per supported locale (trashed
//! shops keep theirs reserved) and an optional currency.

use laravel::db::AnyTransaction;
use money_for_rust_laravel::{MoneyBlueprint};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("shops", |table| {
            table.id();
            table.jsonb("name");
            table.jsonb("slug");
            table.currency_code("currency", true);
            table.timestamps();
            table.soft_deletes();
        })
        .await?;

    crate::support::slugs::ensure_indexes(tx, "shops", Vec::new()).await
}
