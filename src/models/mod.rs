//! The package's models, each with its factory.

mod cart;
mod cart_item;
mod category;
mod order;
mod order_item;
mod pivots;
mod product;
mod product_option;
mod product_option_value;
mod product_variant;
mod shop;
mod stock_adjustment;
mod tax_rate;

pub use cart::{Cart, CartFactory};
pub use cart_item::{CartItem, CartItemFactory};
pub use category::{Category, CategoryFactory};
pub use order::{Order, OrderFactory};
pub use order_item::{OrderItem, OrderItemFactory};
pub use pivots::{CategoryProduct, ProductVariantOptionValue};
pub use product::{Product, ProductFactory};
pub use product_option::{ProductOption, ProductOptionFactory};
pub use product_option_value::{ProductOptionValue, ProductOptionValueFactory};
pub use product_variant::{ProductVariant, ProductVariantFactory};
pub use shop::{Shop, ShopFactory};
pub use stock_adjustment::{StockAdjustment, StockAdjustmentFactory};
pub use tax_rate::{TaxRate, TaxRateFactory};

/// Now, on a whole second (what the timestamp columns store).
pub(crate) fn now() -> laravel::time::Timestamp {
    let now = laravel::now().timestamp();
    laravel::time::Timestamp::from_second(now.as_second()).unwrap_or(now)
}

/// The current locale (`en` outside an application).
pub(crate) fn locale() -> String {
    package_toolkit_for_rust_laravel::locale::current()
}

/// The translation of `map` in `locale`, with the configured fallback (the PHP `getTranslation`).
pub(crate) fn translate(map: &crate::Translations, locale: Option<&str>) -> Option<String> {
    let fallback = crate::ShopsConfig::current().fallback_locale();
    let locale = locale.map_or_else(self::locale, str::to_owned);
    map.translate(&locale, Some(&fallback)).map(str::to_owned)
}

/// Fills a new shop-owned row's `shop_id` from the bound shop, unless it names one (the PHP
/// `BelongsToShop` creating listener).
pub(crate) async fn fill_shop<M: laravel::model::Model>(
    draft: &mut laravel::model::Draft<M>,
    column: laravel::model::Column<M, Option<i64>>,
) {
    if draft.get(column).copied().flatten().is_none()
        && let Some(id) = crate::CurrentShop::id().await
    {
        draft.set(column, Some(id));
    }
}
