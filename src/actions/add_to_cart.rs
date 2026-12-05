use laravel::model::{create, update};
use money_for_rust_laravel::MoneyColumns;

use crate::actions::transaction;
use crate::error::ShopsError;
use crate::models::{Cart, CartItem, ProductVariant};
use crate::quantity;

/// Adds a variant to a cart, snapshotting its name, SKU, price and tax class onto the line. A
/// variant the cart already holds increments that line instead of opening a second one.
///
/// The read-then-write runs under the cart's row lock, so two concurrent adds of the same variant
/// (a double-clicked button) land on one line, and the merged quantity is checked against the
/// stored line, never a stale copy.
#[derive(Clone, Copy, Debug, Default)]
pub struct AddToCart;

impl AddToCart {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Adds `quantity` of `variant` to `cart`; the line as saved.
    ///
    /// # Errors
    ///
    /// [`ShopsError::InvalidQuantity`] when the quantity (or the merged line) is not
    /// 1..=32767, a money error when the variant is priced in another currency than the cart.
    pub async fn execute(&self, cart: &Cart, variant: &ProductVariant, quantity: i64) -> Result<CartItem, ShopsError> {
        quantity::assert_valid(quantity)?;
        let price = variant.price()?;
        crate::support::same_currency(&cart.money_currency()?, price.currency())?;
        let name = variant.display_name().await?;
        transaction(async || {
            Cart::query()
                .filter(Cart::id.eq(cart.id))
                .lock_for_update()
                .first()
                .await?;
            let existing = CartItem::query()
                .filter(
                    CartItem::cart_id.eq(cart.id)
                        & CartItem::product_variant_id.eq(Some(variant.id))
                        & CartItem::kept(),
                )
                .order_by(CartItem::id.asc())
                .first()
                .await?;
            if let Some(mut existing) = existing {
                // The merged line must still be a valid quantity.
                quantity::assert_valid(existing.quantity.saturating_add(quantity))?;
                update!(existing { quantity += quantity }).await?;
                return Ok(existing);
            }
            let (price_minor, currency) = MoneyColumns::write("price", &price)?;
            Ok(create!(CartItem {
                cart_id: cart.id,
                product_variant_id: Some(variant.id),
                name,
                sku: Some(variant.sku.clone()),
                quantity,
                price_minor,
                currency,
                tax_class: variant.tax_class.clone(),
            })
            .await?)
        })
        .await
    }
}
