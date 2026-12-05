use laravel::model::update;

use crate::error::ShopsError;
use crate::models::{Cart, CartItem, now};

/// Empties a cart: every line is removed (soft-deleted); the cart itself (owner, token, coupon
/// code) stays. Checkout runs it once the order is placed.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClearCart;

impl ClearCart {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Removes every line of `cart`; the cart as stored.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn execute(&self, cart: &Cart) -> Result<Cart, ShopsError> {
        update!(CartItem::query().filter(CartItem::cart_id.eq(cart.id) & CartItem::kept()) {
            deleted_at: Some(now()),
        })
        .await?;
        cart.reload().await
    }
}
