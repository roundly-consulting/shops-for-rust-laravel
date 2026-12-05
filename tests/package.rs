//! The crate follows the package rules.

const DIR: &str = env!("CARGO_MANIFEST_DIR");

#[test]
fn runtime_dependencies_follow_the_policy() {
    // `image` (and its `simd-adler32`) arrive through media-library (catalog images); `rsa` (key
    // generation only, D10) through crypto, which attributes builds on.
    testing_for_rust_laravel::deps::assert_runtime_deps_allowed(DIR, &["async-trait", "image", "simd-adler32", "rsa"]);
}

#[test]
fn the_manifest_keeps_the_package_rules() {
    testing_for_rust_laravel::manifest::assert_manifest_conforms(DIR);
}

#[test]
fn the_manager_reaches_every_action() {
    testing_for_rust_laravel::api::assert_manager_reaches_every_action(DIR, 11);
}
