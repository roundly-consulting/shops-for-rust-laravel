# Changelog

All notable changes to `shops-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## Unreleased

### Added

- Port of `shops-for-laravel` 2.x: shops, translatable products and categories with per-shop
  slugs, publishing and soft deletes, variants with options and a default variant per product,
  catalog images through the media library, reviews with verified purchases, and the product
  spec sheet through the attributes package.
- Stock with a ledger (`StockAdjustment`), reservations, signs per reason, untracked variants and
  the `StockRanLow` crossing, under a row lock.
- Carts, checkout (`PlaceOrder`: snapshots, reservation, coupon redemption, shipping quote, order
  numbers with a unique-race retry), the order status machine with its stamps and events,
  charging through a `PaymentGateway`, and store credit (apply, return on cancel, grant on
  refund).
- Gross and net pricing with per-line rounding, discounts spread over the lines and a VAT summary
  (`Price`), with config and database tax resolvers.
- The `shops()` helper, `ShopsManager`, the cart / order / inventory / coupons handles, the
  recording `ShopsFake`, factories for every model, and golden tests against the PHP twin's
  schema, pricing and scenario fixtures.
