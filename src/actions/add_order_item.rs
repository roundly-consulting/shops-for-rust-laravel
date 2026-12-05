use laravel::model::create;
use money_for_rust_laravel::MoneyColumns;

use crate::error::ShopsError;
use crate::models::{CartItem, Order, OrderItem, ProductVariant};
use crate::quantity;

/// Adds a variant to an order as a line, snapshotting its name, SKU, price and tax class (from
/// the cart line it came from, when given: what the customer saw) and the tax rate that class
/// resolves to for the order's shop and destination, so later catalog or rate changes never
/// alter a placed order. The order's own currency is enforced.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AddOrderItem;

impl AddOrderItem {
    pub(crate) async fn execute(
        order: &Order,
        variant: &ProductVariant,
        quantity: i64,
        from: Option<&CartItem>,
    ) -> Result<OrderItem, ShopsError> {
        quantity::assert_valid(quantity)?;
        let (price, tax_class) = match from {
            Some(line) => (line.price()?, line.tax_class.clone()),
            None => (variant.price()?, variant.tax_class.clone()),
        };
        crate::support::same_currency(&order.money_currency()?, price.currency())?;
        let rate = order.tax_rate_for(&tax_class).await?;
        let (name, sku) = match from {
            Some(line) => (line.name.clone(), line.sku.clone()),
            None => (variant.display_name().await?, Some(variant.sku.clone())),
        };
        let (price_minor, currency) = MoneyColumns::write("price", &price)?;
        Ok(create!(OrderItem {
            shop_id: order.shop_id,
            order_id: order.id,
            product_id: Some(variant.product_id),
            product_variant_id: Some(variant.id),
            name,
            sku,
            quantity,
            price_minor,
            currency,
            tax_class,
            tax_rate: Some(rate.basis_points),
            tax_label: rate.label,
        })
        .await?)
    }
}
