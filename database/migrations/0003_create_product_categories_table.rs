//! Categories: translatable name/description, per-shop per-locale unique slugs, publishing.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("product_categories", |table| {
            table.id();
            table.foreign_id("shop_id").nullable().references("shops").null_on_delete();
            table.jsonb("name");
            table.jsonb("slug");
            table.jsonb("description").nullable();
            table.timestamp("published_at").nullable();
            table.timestamps();
            table.soft_deletes();
        })
        .await?;

    crate::support::slugs::ensure_indexes(tx, "product_categories", vec!["shop_id".to_owned()]).await
}
