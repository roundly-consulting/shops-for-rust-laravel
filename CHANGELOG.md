# Changelog

All notable changes to `shops-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## 0.2.0 - 2026-12-17

### Changed

- Builds on Laravel Rust 0.4 (`laravel-rust = "0.4"`) and the 0.2 roundly crates.
- **Breaking:** with `ulid-keys`, `HostKey` is the framework's `laravel::str::Ulid` (lower case, as PHP's
  `HasUlids` stores it) instead of the toolkit's removed `LowerUlid`. Keys still read all lower or all
  upper case; mixed case is still refused.

## 0.1.0 - 2026-12-16

### Added

- Port of `shops-for-laravel` 2.x: shops, translatable products and categories with per-shop
  slugs, publishing and soft deletes, variants with options and a default variant per product,
  catalog images through the media library, reviews with verified purchases, and the product
  spec sheet through the attributes package.
- Stock with a ledger (`StockAdjustment`), reservations, signs per reason, untracked variants and
  the `StockRanLow` crossing, under a row lock.
- Carts, checkout (`PlaceOrder`: snapshots, reservation, coupon redemption, shipping quote, order
  numbers with a unique-race retry), the order status machine with its stamps and events,
  charging through a `PaymentGateway`, and store credit (apply, return on cancel and on every
  refund, grant the gateway's share on refund with `SHOPS_REFUND_TO_STORE_CREDIT`).
- Gross and net pricing with per-line rounding, discounts spread over the lines and a VAT summary
  (`Price`), with config and database tax resolvers.
- The `shops()` helper, `ShopsManager`, the cart / order / inventory / coupons handles, the
  recording `ShopsFake`, factories for every model, and golden tests against the PHP twin's
  schema, pricing and scenario fixtures.
- `ProductFactory::with_price` / `with_variant`, and `CurrentShopHandle` (what `shops().current()`
  returns) with `&self` methods.
- UUID and ULID customer keys, as PHP's `shops.key_type`: the `uuid-keys` / `ulid-keys` features
  (`HostKey`, also on credits, addresses and coupons); a stock reference is then a string morph
  that holds a host key or the shop's own order key. A setting other than the build's type stops
  the boot.
- Builds on Laravel Rust 0.3 (`laravel-rust = "0.3"`); migrations take 0.3's `Transaction`.
  `Shop`, `Product` and `Category` implement the toolkit's `SoftDeletable` (`deleted_at`), which
  sluggable and attributes now require, so both hide a trashed row where PHP's `SoftDeletes` scope
  does.
- With `ulid-keys`, `HostKey` is the toolkit's `LowerUlid`: customer, cart owner and stock reference
  keys are bound and stored lower case, as PHP's `HasUlids` writes them, so rows the PHP twin wrote
  match on PostgreSQL and SQLite. A ULID-keyed host model's key field is a `LowerUlid` now. A ULID
  key reads in lower or upper case (it read upper case only); mixed case is still `UnsupportedKey`.

### Fixed

- MySQL: concurrent checkouts no longer fail with a duplicate order number (the number generator
  also reads the committed orders beside the transaction).
- Checkout, cancel and fulfilment lock their variants in key order before any line references
  them, so orders with the same variants in opposite order no longer deadlock.
- A charge is recorded (`charged_at`, `payment_reference`) before the move to Paid; a failed
  settlement keeps the record and a retry settles without charging the gateway again.
- A failing listener no longer turns a committed checkout, stock move or status change into an
  error, and the refund's store credit is granted inside the refund's own transaction.
- Store credit applies only to a New or InProgress order of a creditable buyer; a checkout
  discount in another currency is refused; stock stays within the 32-bit columns; host writes of
  a line quantity are checked; `"05"`-style keys are refused; verified purchases take one query.
- `CurrentShop::run`/`run_id` bind per task: overlapping runs in one request (`join!`) each see
  their own shop and leave the request's binding as it was. A trashed shop bound by id is not
  current (`get()` clears the binding), as in PHP.
- Store credit for an order without a buyer is `StoreCreditNoBuyer` (422, naming the order
  number), not a 404 for a `customer` keyed by the order id.
- A return against a trashed order checks that order's lines (as PHP does) instead of refusing
  it; an order reference that doesn't exist is `NotFound` rather than a `ForeignItem` message
  showing its key as an order number.
