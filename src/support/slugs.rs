//! What the slug indexes cover: sluggable's locales and maximum length.

use std::sync::Arc;

use sluggable_for_rust_laravel::{ConfigSlugLocales, SlugLocales, SluggableConfig};

fn config() -> SluggableConfig {
    laravel::context::Context::current()
        .and_then(|_| laravel::config().get::<SluggableConfig>().cloned())
        .unwrap_or_else(SluggableConfig::defaults)
}

/// The locales sluggable slugs in: a bound `SlugLocales` (the translatable twin's), else its
/// configured ones.
pub(crate) async fn locales() -> Vec<String> {
    let bound: Option<Arc<dyn SlugLocales>> = if laravel::context::Context::current().is_some() {
        laravel::resolve::<dyn SlugLocales>().await.ok().map(Arc::from)
    } else {
        None
    };
    bound.map_or_else(
        || ConfigSlugLocales::new(config()).supported(),
        |locales| locales.supported(),
    )
}

/// The longest slug.
pub(crate) fn max_length() -> usize {
    usize::try_from(config().max_length.get()).unwrap_or(255)
}

/// Creates one unique slug index per supported locale on `table.slug` (trashed rows keep their
/// slug reserved), within `scope`: the PHP twin's `SlugIndexes::ensure(SlugIndexSpec::localeMap(..))`.
pub(crate) async fn ensure_indexes(
    tx: &mut laravel::db::AnyTransaction<'_>,
    table: &str,
    scope: Vec<String>,
) -> laravel::Result<()> {
    use laravel::db::sqlx::AssertSqlSafe;
    use sluggable_for_rust_laravel::{Engine, SlugIndexSpec, SlugStorage, plan};

    let spec = SlugIndexSpec {
        table: table.to_owned(),
        column: "slug".to_owned(),
        storage: SlugStorage::LocaleMap,
        scope,
        include_trashed: true,
        locales: locales().await,
        deleted_at: "deleted_at".to_owned(),
        max_length: max_length(),
        connection: None,
    };
    let planned = plan(&spec, Engine::of(tx.driver())).map_err(laravel::Error::from)?;
    for index in planned {
        for statement in index.statements {
            tx.query(AssertSqlSafe(statement)).unprepared().await?;
        }
    }
    Ok(())
}
