use laravel::model::update;

use crate::error::ShopsError;
use crate::models::{Cart, CartItem, now};

/// Removes one line from a cart (a soft delete). A line of another cart is refused and left
/// untouched.
#[derive(Clone, Copy, Debug, Default)]
pub struct RemoveFromCart;

impl RemoveFromCart {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Removes `item` from `cart`.
    ///
    /// # Errors
    ///
    /// [`ShopsError::ForeignItem`] for a line of another cart, or a database error.
    pub async fn execute(&self, cart: &Cart, item: &CartItem) -> Result<(), ShopsError> {
        if item.cart_id != cart.id {
            return Err(ShopsError::foreign_line(item.id, cart.id));
        }
        let mut removed = item.clone();
        update!(removed {
            deleted_at: Some(now())
        })
        .await?;
        Ok(())
    }
}
