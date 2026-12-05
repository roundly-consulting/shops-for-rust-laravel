//! The package's listener: the default variant of a new product. (A refund's store credit is
//! granted inside the refund's transaction, see `TransitionOrderStatus`.)

use laravel::event::{Event, listener};
use laravel::model::Created;

use crate::error::framework;
use crate::models::Product;

/// A new product gets its default variant in the same transaction (the PHP `created` listener of
/// `HasVariants`). A quiet create skips it, as Eloquent's does.
#[listener(at_dispatch)]
async fn create_default_variant(event: Event<Created<Product>>) -> laravel::Result<()> {
    event.model.ensure_default_variant().await.map_err(framework)
}
