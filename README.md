<!-- roundly-hero:start -->
<p align="center">
  <a href="https://roundly-consulting.com/open-source/docs/shops-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=shops-for-rust-laravel">
    <img src="https://raw.githubusercontent.com/roundly-consulting/shops-for-rust-laravel/main/art/hero.png" alt="Shops for Rust Laravel — Roundly open source" width="100%">
  </a>
</p>
<!-- roundly-hero:end -->

<!-- roundly-badges:start -->
<p align="center">
  <a href="https://crates.io/crates/shops-for-rust-laravel"><img src="https://img.shields.io/crates/v/shops-for-rust-laravel?style=flat-square&label=release" alt="Latest release"></a>
  <a href="https://docs.rs/shops-for-rust-laravel"><img src="https://img.shields.io/docsrs/shops-for-rust-laravel?style=flat-square&label=docs.rs" alt="docs.rs"></a>
  <a href="https://github.com/roundly-consulting/shops-for-rust-laravel/actions/workflows/run-tests.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/shops-for-rust-laravel/run-tests.yml?branch=main&style=flat-square&label=tests" alt="Tests"></a>
  <a href="https://github.com/roundly-consulting/shops-for-rust-laravel/actions/workflows/lint.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/shops-for-rust-laravel/lint.yml?branch=main&style=flat-square&label=lint" alt="Lint"></a>
  <a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/donate-support%20our%20open%20source-F24E29?style=flat-square&logo=stripe&logoColor=white" alt="Donate"></a>
  <a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/patreon-become%20a%20patron-F96854?style=flat-square&logo=patreon&logoColor=white" alt="Patreon"></a>
  <a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=shops-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=flat-square&logo=bitcoin&logoColor=white" alt="Crypto"></a>
</p>
<!-- roundly-badges:end -->

# Shops for Rust Laravel

A complete storefront backend for Laravel Rust: shops, a translatable catalog with variants and
options, stock with a ledger, carts, checkout, VAT pricing, coupons, store credit, payments and
fulfilment. The Rust twin of [shops-for-laravel](https://github.com/roundly-consulting/shops-for-laravel),
on the same tables and wire formats.

## Installation

Requires Rust 1.99 and Laravel Rust 0.3.

```bash
cargo add shops-for-rust-laravel
cargo add money-for-rust-laravel
cargo add media-library-for-rust-laravel
cargo add sluggable-for-rust-laravel
cargo add attributes-for-rust-laravel
cargo add coupons-for-rust-laravel
cargo add credits-for-rust-laravel
cargo add addresses-for-rust-laravel
cargo add reviews-for-rust-laravel
```

The companion crates are direct dependencies because you register their providers. Your app's own
`laravel-rust` driver feature (`database-postgres`, `database-mysql` or `database-sqlite`) completes
the build; the crate's driver features are for its standalone builds, tests and docs.rs only.
Customers keyed by UUID or ULID (`SHOPS_KEY_TYPE`) enable a feature in `Cargo.toml`:

```toml
shops-for-rust-laravel = { version = "0.1", features = ["uuid-keys"] } # or "ulid-keys"
```

Register the providers it builds on, then its own (catalog images live in the media library):

```rust
Application::configure().with_providers(|providers| {
    providers.add(
        MediaLibraryServiceProvider::default()
            .model::<Product>()
            .model::<ProductVariant>()
            .model::<Category>()
            .model::<Review>(),
    );
    providers.add(MoneyServiceProvider);
    providers.add(SluggableServiceProvider);
    providers.add(AttributesServiceProvider::new());
    providers.add(CouponsServiceProvider);
    providers.add(CreditsServiceProvider::new());
    providers.add(AddressesServiceProvider);
    providers.add(ReviewsServiceProvider::new());
    providers.add(ShopsServiceProvider::new());
});
```

## Usage

Stock a product (every product is created with a default variant), then sell it:

```rust
use laravel::model::create;
use money_for_rust_laravel::Money;
use shops_for_rust_laravel::{Address, Cart, PlaceOrderData, Product, Translations, shops};

let product = create!(Product { name: Translations::single("en", "Sparkling Water") }).await?;
let variant = product.default_variant().await?.expect("every product has one");
let variant = variant.set_price(&Money::of_minor(199, "EUR")?).await?;

let shop = shops().await?;
shop.inventory(&variant).receive(50, None, Some("Opening stock")).await?;

let cart = create!(Cart { currency: "EUR".to_owned() }).await?;
shop.cart(&cart).add(&variant, 2).await?;
shop.cart(&cart).price(None).await?.final_price()?;   // 3.98 EUR, tax included

let address = Address::new("Ada Lovelace", "1 Analytical Way", "London", "EC1A 1AA", "GB");
let order = shop.cart(&cart).checkout(PlaceOrderData::new().shipping(address)).await?;
// stock reserved, cart emptied, OrderPlaced fired

shop.order(&order).charge().await?;   // through your PaymentGateway → Paid
shop.order(&order).fulfil().await?;   // the reservation becomes a sale
```

<!-- roundly-docs:start -->
## Documentation

The full documentation (configuration, every feature and its API, and testing) lives on our
website: **[roundly-consulting.com/open-source/docs/shops-for-rust-laravel](https://roundly-consulting.com/open-source/docs/shops-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=shops-for-rust-laravel)**

Release notes are in [CHANGELOG.md](CHANGELOG.md). To contribute, see the
[contributing guide](https://github.com/roundly-consulting/.github/blob/main/CONTRIBUTING.md).
<!-- roundly-docs:end -->

<!-- roundly-support:start -->
## Support our work

This crate is free and open source, built and maintained by
[Roundly Consulting](https://roundly-consulting.com/open-source?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=shops-for-rust-laravel).
If it saves you time, please consider supporting our open-source work — a one-time donation, a
monthly pledge on Patreon or a crypto donation helps fund maintenance, new features and new
packages.

<a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/Donate-Support%20Roundly%20open%20source-F24E29?style=for-the-badge&logo=stripe&logoColor=white" alt="Donate to Roundly open source"></a>
<a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/Patreon-Become%20a%20patron-F96854?style=for-the-badge&logo=patreon&logoColor=white" alt="Become a patron on Patreon"></a>
<a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=shops-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/Crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=for-the-badge&logo=bitcoin&logoColor=white" alt="Donate crypto: BTC, ETH, BNB or SOL"></a>
<!-- roundly-support:end -->

## License

The MIT License (MIT). See [LICENSE.md](LICENSE.md).
