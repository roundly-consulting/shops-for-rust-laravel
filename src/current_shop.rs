//! The shop the running request, command or scoped block belongs to (the PHP scoped
//! `CurrentShop`).

use std::sync::{Arc, Mutex, PoisonError};

use laravel::context::Context;

use crate::error::ShopsError;
use crate::models::Shop;

#[derive(Clone, Debug)]
enum Binding {
    Shop(Box<Shop>),
    Id(i64),
}

/// The context's slot, memoized once per context (`laravel::once`): a request, a command and each
/// job are contexts of their own, and the memo is never serialized, so a shop bound in a request
/// never travels into a job it dispatches (the PHP twin's scoped binding is dropped before each
/// queued job for the same reason).
#[derive(Debug, Default)]
struct Slot(Mutex<Option<Binding>>);

impl Slot {
    fn read(&self) -> Option<Binding> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn write(&self, binding: Option<Binding>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = binding;
    }
}

tokio::task_local! {
    /// The slot of the innermost [`CurrentShop::run`] on this task: overlapping runs in one
    /// request (`join!`) each see their own shop, and the request's slot stays untouched.
    static SCOPED: Arc<Slot>;
}

async fn slot() -> Option<Arc<Slot>> {
    if let Ok(scoped) = SCOPED.try_with(Arc::clone) {
        return Some(scoped);
    }
    Context::current()?;
    Some(laravel::once(|| async { Arc::new(Slot::default()) }).await)
}

async fn read() -> Option<Binding> {
    slot().await?.read()
}

async fn write(binding: Option<Binding>) {
    if let Some(slot) = slot().await {
        slot.write(binding);
    }
}

/// The shop new shop-owned records are filed under when they don't name one: their `creating`
/// hook fills `shop_id` from it. An explicitly set `shop_id` always wins; with nothing bound,
/// nothing is filled. Bound per request or command (outside an application it is never set).
#[derive(Debug, Clone, Copy, Default)]
pub struct CurrentShop;

impl CurrentShop {
    /// Binds `shop` for the rest of the request.
    pub async fn set(shop: &Shop) {
        write(Some(Binding::Shop(Box::new(shop.clone())))).await;
    }

    /// Binds the shop with key `id` for the rest of the request (loaded on the first
    /// [`get`](Self::get)).
    pub async fn set_id(id: i64) {
        write(Some(Binding::Id(id))).await;
    }

    /// The bound shop, if any (a shop bound by id is loaded once).
    ///
    /// # Errors
    ///
    /// A database error loading a shop bound by id.
    pub async fn get() -> Result<Option<Shop>, ShopsError> {
        match read().await {
            None => Ok(None),
            Some(Binding::Shop(shop)) => Ok(Some(*shop)),
            Some(Binding::Id(id)) => {
                // A trashed or deleted shop isn't current: the binding goes, as PHP's `find()`
                // leaves it null.
                let shop = Shop::query().filter(Shop::id.eq(id) & Shop::kept()).first().await?;
                if matches!(read().await, Some(Binding::Id(bound)) if bound == id) {
                    write(shop.clone().map(|shop| Binding::Shop(Box::new(shop)))).await;
                }
                Ok(shop)
            }
        }
    }

    /// The bound shop's key, if any.
    pub async fn id() -> Option<i64> {
        match read().await? {
            Binding::Shop(shop) => Some(shop.id),
            Binding::Id(id) => Some(id),
        }
    }

    /// Unbinds the shop.
    pub async fn forget() {
        write(None).await;
    }

    /// Runs `future` with `shop` bound, then restores the previous binding (also when the future
    /// fails or is dropped).
    pub async fn run<F: Future>(shop: &Shop, future: F) -> F::Output {
        Self::scoped(Binding::Shop(Box::new(shop.clone())), future).await
    }

    /// Like [`run`](Self::run), with the shop given by key.
    pub async fn run_id<F: Future>(id: i64, future: F) -> F::Output {
        Self::scoped(Binding::Id(id), future).await
    }

    async fn scoped<F: Future>(binding: Binding, future: F) -> F::Output {
        if Context::current().is_none() {
            return future.await;
        }
        let slot = Arc::new(Slot::default());
        slot.write(Some(binding));
        SCOPED.scope(slot, future).await
    }
}

/// [`CurrentShop`] as a value, for `shops().await?.current()` (the PHP `Shops::current()`): the
/// same binding, through `&self` methods.
#[derive(Clone, Copy, Debug, Default)]
pub struct CurrentShopHandle;

impl CurrentShopHandle {
    /// Binds `shop` for the rest of the request ([`CurrentShop::set`]).
    pub async fn set(&self, shop: &Shop) {
        CurrentShop::set(shop).await;
    }

    /// Binds the shop with key `id` ([`CurrentShop::set_id`]).
    pub async fn set_id(&self, id: i64) {
        CurrentShop::set_id(id).await;
    }

    /// The bound shop, if any ([`CurrentShop::get`]).
    ///
    /// # Errors
    ///
    /// A database error loading a shop bound by id.
    pub async fn get(&self) -> Result<Option<Shop>, ShopsError> {
        CurrentShop::get().await
    }

    /// The bound shop's key, if any.
    pub async fn id(&self) -> Option<i64> {
        CurrentShop::id().await
    }

    /// Unbinds the shop.
    pub async fn forget(&self) {
        CurrentShop::forget().await;
    }

    /// Runs `future` with `shop` bound ([`CurrentShop::run`]).
    pub async fn run<F: Future>(&self, shop: &Shop, future: F) -> F::Output {
        CurrentShop::run(shop, future).await
    }

    /// Runs `future` with the shop with key `id` bound ([`CurrentShop::run_id`]).
    pub async fn run_id<F: Future>(&self, id: i64, future: F) -> F::Output {
        CurrentShop::run_id(id, future).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn it_is_inert_outside_an_application() {
        CurrentShop::set_id(5).await;
        assert_eq!(CurrentShop::id().await, None);
        CurrentShop::forget().await;
        assert_eq!(CurrentShop::run_id(5, async { CurrentShop::id().await }).await, None);
    }
}
