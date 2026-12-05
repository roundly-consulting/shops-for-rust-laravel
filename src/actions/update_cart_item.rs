use laravel::model::update;

use crate::error::ShopsError;
use crate::models::{Cart, CartItem, now};
use crate::quantity;

/// Sets a cart line's quantity. Zero removes the line (and answers none); a negative or
/// out-of-range quantity is refused. A line of another cart is refused before anything is
/// written.
#[derive(Clone, Copy, Debug, Default)]
pub struct UpdateCartItem;

impl UpdateCartItem {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Sets `item`'s quantity to `quantity`; the line as saved, none when 0 removed it.
    ///
    /// # Errors
    ///
    /// [`ShopsError::ForeignItem`] for a line of another cart, [`ShopsError::InvalidQuantity`]
    /// below 0 or above 32767.
    pub async fn execute(&self, cart: &Cart, item: &CartItem, quantity: i64) -> Result<Option<CartItem>, ShopsError> {
        if item.cart_id != cart.id {
            return Err(ShopsError::foreign_line(item.id, cart.id));
        }
        let mut saved = item.clone();
        if quantity == 0 {
            update!(saved {
                deleted_at: Some(now())
            })
            .await?;
            return Ok(None);
        }
        let quantity = quantity::assert_valid(quantity)?;
        update!(saved { quantity }).await?;
        Ok(Some(saved))
    }
}
