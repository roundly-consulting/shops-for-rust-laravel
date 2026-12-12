//! Shops for Laravel Rust: a multi-shop catalog (products, variants, options, categories with
//! translated names and per-shop slugs), carts, checkout into orders with snapshotted prices, tax,
//! discounts and shipping, an order status machine, row-locked inventory with a ledger, payments
//! with store credit, and coupons, reviews, attributes and media from our sibling crates.
//!
//! The public API comes in three layers that run the same code:
//!
//! - [`shops()`]: the facade stand-in, resolving the [`ShopsApi`] contract from the container
//!   (a test can swap in [`ShopsFake`]), with the scoped handles `cart(..)`, `order(..)`,
//!   `inventory(..)` and `coupons()`;
//! - [`ShopsManager`]: the contract's implementation, for dependency injection;
//! - [`actions`]: the use cases themselves.
//!
//! Register the provider, with the catalog models on the media library (their images live there):
//!
//! ```ignore
//! Application::configure().with_providers(|providers| {
//!     providers.add(
//!         MediaLibraryServiceProvider::default()
//!             .model::<Product>()
//!             .model::<ProductVariant>()
//!             .model::<Category>(),
//!     );
//!     providers.add(ShopsServiceProvider::new().creditable::<User>());
//! });
//! ```
//!
//! **Soft deletes.** Laravel Rust has no global scopes, so `Product::query()` (and every other
//! model's) returns trashed rows too. The API, the model relations and the resolvers filter
//! `kept()` themselves; add it to your own queries. `trash()` soft-deletes, `delete()` deletes for
//! good.
//!
//! **The current shop** ([`CurrentShop`]) lives in the request's context: it fills a new product's,
//! category's, cart's, order's or order line's `shop_id` (never a tax rate's) and never travels
//! into a queued job.

// The charge's settlement nests the status machine's async blocks deep enough to pass rustc
// 1.99's default query depth.
#![recursion_limit = "256"]

use laravel::container::Inject;

pub mod actions;
mod address;
mod config;
mod contract;
mod current_shop;
pub mod data;
mod discounts;
mod enums;
mod error;
pub mod events;
mod fake;
mod handles;
mod keys;
mod listeners;
mod manager;
mod media;
mod models;
mod numbers;
mod payments;
mod pricing;
mod provider;
pub mod quantity;
mod reviews;
mod services;
mod shipping;
mod support;
mod tax;
mod translations;

pub use address::{Address, AddressBook, OrderAddresses};
pub use config::{ShopsConfig, TAX_RATE_DEFAULTS, VERIFIED_PURCHASES_DATABASE, VERIFIED_PURCHASES_NULL};
pub use contract::ShopsApi;
pub use current_shop::{CurrentShop, CurrentShopHandle};
pub use data::PlaceOrderData;
pub use discounts::{CouponPackageDiscountResolver, DiscountResolver, DiscountResult};
pub use enums::{PriceType, Status, StockReason};
pub use error::ShopsError;
pub use fake::{AdjustedStock, CartChange, ChargedOrder, PlacedOrder, ShopsFake};
pub use handles::{CartHandle, CouponsHandle, InventoryHandle, OrderHandle};
pub use keys::{HostKey, ReferenceKey, host_key_type};
pub use manager::ShopsManager;
pub use media::CATALOG_IMAGE_MIME_TYPES;
pub use models::{
    Cart, CartFactory, CartItem, CartItemFactory, Category, CategoryFactory, CategoryProduct, Order, OrderFactory,
    OrderItem, OrderItemFactory, Product, ProductFactory, ProductOption, ProductOptionFactory, ProductOptionValue,
    ProductOptionValueFactory, ProductVariant, ProductVariantFactory, ProductVariantOptionValue, Shop, ShopFactory,
    StockAdjustment, StockAdjustmentFactory, TaxRate, TaxRateFactory,
};
pub use numbers::{DefaultNumberGenerator, NumberGenerator, PendingOrder};
pub use payments::{NullPaymentGateway, PaymentGateway, PaymentResult};
pub use pricing::{Price, PriceBuilder, PriceLine};
pub use provider::ShopsServiceProvider;
pub use reviews::{DatabaseVerifiedPurchaseResolver, NullVerifiedPurchaseResolver, VerifiedPurchaseResolver};
pub use shipping::{FreeShippingMethod, ShippingMethod};
pub use tax::{ConfigTaxResolver, DatabaseTaxResolver, TaxRateValue, TaxResolver, normalize_country};
pub use translations::Translations;

// Hosts implement the contracts (`async_trait`), pass host models (`ModelRef`) and read enum
// labels (`Helpers`) without adding the toolkit or the enums crate themselves.
pub use enums_for_rust_laravel::Helpers;
pub use package_toolkit_for_rust_laravel::async_trait;
pub use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

/// The package's API, as registered in the container: the manager, or a fake in tests.
///
/// # Errors
///
/// [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication) outside a running
/// application (never a panic), or the container's error when the provider isn't registered.
pub async fn shops() -> laravel::Result<Inject<dyn ShopsApi>> {
    package_toolkit_for_rust_laravel::app::resolve::<dyn ShopsApi>().await
}
