//! The crate follows the package rules.

const DIR: &str = env!("CARGO_MANIFEST_DIR");

#[test]
fn runtime_dependencies_follow_the_policy() {
    // `image` (and its `simd-adler32`) arrive through media-library (catalog images); `rsa` (key
    // generation only, D10) through crypto, which attributes builds on.
    testing_for_rust_laravel::deps::assert_runtime_deps_allowed(
        DIR,
        &["sha3", "async-trait", "image", "simd-adler32", "rsa", "p384", "p521"],
    );
}

#[test]
fn the_manifest_keeps_the_package_rules() {
    testing_for_rust_laravel::manifest::assert_manifest_conforms(DIR);
}

#[test]
fn the_manager_reaches_every_action() {
    testing_for_rust_laravel::api::assert_manager_reaches_every_action(DIR, 11);
}

#[tokio::test]
async fn outside_an_application_the_api_is_an_error_not_a_panic() {
    let error = shops_for_rust_laravel::shops()
        .await
        .err()
        .unwrap_or_else(|| panic!("resolved without an app"));
    assert!(
        error.to_string().contains("needs a running Laravel Rust application"),
        "{error}"
    );
}
