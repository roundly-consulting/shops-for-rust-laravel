//! The PHP twin's pricing contract: gross and net, discounts spread over the lines, per-line
//! rounding, tax summaries and every currency exponent, byte for byte.

mod common;

use money_for_rust_laravel::Money;
use serde_json::{Map, Value, json};
use shops_for_rust_laravel::{ConfigTaxResolver, Price, PriceLine, PriceType, TaxRateValue};

use common::price_json;

type Line = (&'static str, &'static str, i64, i64);

/// name, lines (minor, currency, quantity, basis points), price type, discount, shipping, free.
type Case = (&'static str, Vec<Line>, PriceType, Option<i64>, i64, bool);

// The cases mirror the PHP twin's fixture test one for one.
#[allow(clippy::too_many_lines)]
#[tokio::test]
async fn the_pricing_matches_the_php_twin() {
    let cases: Vec<Case> = vec![
        (
            "gross_single_20",
            vec![("120", "EUR", 1, 2000)],
            PriceType::Gross,
            None,
            0,
            false,
        ),
        (
            "net_single_20_shipping",
            vec![("1000", "EUR", 1, 2000)],
            PriceType::Net,
            None,
            500,
            false,
        ),
        (
            "quantity",
            vec![("199", "EUR", 2, 2000)],
            PriceType::Net,
            None,
            0,
            false,
        ),
        (
            "mixed_classes_net",
            vec![
                ("1000", "EUR", 1, 2000),
                ("1000", "EUR", 1, 1000),
                ("1000", "EUR", 1, 0),
            ],
            PriceType::Net,
            None,
            0,
            false,
        ),
        (
            "mixed_classes_gross",
            vec![("1999", "EUR", 3, 2000), ("2499", "EUR", 1, 1000), ("550", "EUR", 2, 0)],
            PriceType::Gross,
            None,
            490,
            false,
        ),
        (
            "odd_rate_gross",
            vec![("999", "EUR", 1, 850)],
            PriceType::Gross,
            None,
            0,
            false,
        ),
        (
            "odd_rate_net",
            vec![("999", "EUR", 1, 850)],
            PriceType::Net,
            None,
            0,
            false,
        ),
        (
            "fractional_rates",
            vec![("1001", "EUR", 1, 1925), ("333", "EUR", 3, 550), ("7", "EUR", 1, 2100)],
            PriceType::Gross,
            None,
            0,
            false,
        ),
        (
            "discount_spread_gross",
            vec![("1000", "EUR", 1, 2000), ("500", "EUR", 1, 1000), ("333", "EUR", 1, 0)],
            PriceType::Gross,
            Some(250),
            0,
            false,
        ),
        (
            "discount_spread_net",
            vec![("1000", "EUR", 1, 2000), ("500", "EUR", 1, 1000), ("333", "EUR", 1, 0)],
            PriceType::Net,
            Some(250),
            300,
            false,
        ),
        (
            "discount_capped",
            vec![("300", "EUR", 1, 2000)],
            PriceType::Gross,
            Some(1000),
            0,
            false,
        ),
        (
            "discount_zero",
            vec![("300", "EUR", 1, 2000)],
            PriceType::Gross,
            Some(0),
            0,
            false,
        ),
        (
            "free_shipping",
            vec![("1000", "EUR", 1, 2000)],
            PriceType::Net,
            None,
            450,
            true,
        ),
        (
            "yen",
            vec![("1234", "JPY", 2, 1000), ("99", "JPY", 1, 800)],
            PriceType::Gross,
            Some(111),
            0,
            false,
        ),
        (
            "dinar",
            vec![("12345", "KWD", 1, 500), ("1001", "KWD", 4, 1500)],
            PriceType::Net,
            Some(2001),
            0,
            false,
        ),
        ("empty", vec![], PriceType::Gross, None, 0, false),
        (
            "big",
            vec![("92233720368547758070", "EUR", 3, 2000)],
            PriceType::Gross,
            None,
            0,
            false,
        ),
        (
            "rounding_halves",
            vec![("5", "EUR", 1, 2500), ("15", "EUR", 1, 2500), ("25", "EUR", 1, 2500)],
            PriceType::Gross,
            Some(3),
            0,
            false,
        ),
    ];

    let mut out = Map::new();
    for (name, lines, price_type, discount, shipping, free) in cases {
        let currency = lines.first().map_or("USD", |line| line.1);
        let lines = lines
            .iter()
            .map(|(minor, code, quantity, basis_points)| {
                PriceLine::new(Money::of_minor(*minor, *code).expect("money"), *quantity)
                    .expect("line")
                    .tax_rate(Some(TaxRateValue::new(*basis_points, "standard")))
            })
            .collect();
        let price = Price::new(
            lines,
            Money::of_minor(shipping, currency).expect("shipping"),
            price_type,
        )
        .discount(discount.map(|minor| Money::of_minor(minor, currency).expect("discount")))
        .free_shipping(free)
        .currency(money_for_rust_laravel::Currency::of(currency).expect("currency"))
        .resolve_with(&ConfigTaxResolver)
        .await
        .expect("price");
        out.insert(name.to_owned(), price_json(&price));
    }

    // Lines without a snapshotted rate resolve through the config map.
    let resolved = Price::new(
        vec![
            PriceLine::new(common::eur(1200), 1)
                .expect("line")
                .tax_class("standard"),
            PriceLine::new(common::eur(1100), 1).expect("line").tax_class("reduced"),
            PriceLine::new(common::eur(1000), 1).expect("line").tax_class("zero"),
            PriceLine::new(common::eur(600), 1).expect("line").tax_class("luxury"),
        ],
        common::eur(0),
        PriceType::Gross,
    )
    .resolve_with(&ConfigTaxResolver)
    .await
    .expect("price");
    out.insert("config_classes".to_owned(), price_json(&resolved));

    out.insert(
        "errors".to_owned(),
        json!({
            "line_zero_quantity": PriceLine::new(common::eur(100), 0).expect_err("refused").to_string(),
            "line_negative_quantity": PriceLine::new(common::eur(100), -3).expect_err("refused").to_string(),
        }),
    );

    testing_for_rust_laravel::goldens::assert_bytes_match(
        common::DIR,
        "contract/pricing.json",
        common::php_json(&Value::Object(out)).as_bytes(),
    );
}
