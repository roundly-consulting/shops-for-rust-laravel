//! The key type of the host-model columns (the PHP twin's `shops.key_type`: an order's
//! `customer`, a cart's `owner`, a stock adjustment's `reference`), chosen at build time because a
//! model's field types can't follow runtime config.

use package_toolkit_for_rust_laravel::reference::RefKey;

#[cfg(all(feature = "ulid-keys", feature = "uuid-keys"))]
compile_error!("enable one of the `ulid-keys` and `uuid-keys` features, not both");

/// A host model's key as the `customer_id` / `owner_id` columns store it: an integer, or a ULID /
/// UUID with the `ulid-keys` / `uuid-keys` feature (`SHOPS_KEY_TYPE`).
#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
pub type HostKey = i64;
/// A host model's key (the `ulid-keys` feature): the toolkit's
/// [`LowerUlid`](package_toolkit_for_rust_laravel::ulid::LowerUlid), bound and stored lower case as
/// PHP's `HasUlids` writes it.
#[cfg(feature = "ulid-keys")]
pub type HostKey = package_toolkit_for_rust_laravel::ulid::LowerUlid;
/// A host model's key (the `uuid-keys` feature).
#[cfg(feature = "uuid-keys")]
pub type HostKey = laravel::str::Uuid;

/// The host key type this build stores (`bigint`, `ulid` or `uuid`): what `SHOPS_KEY_TYPE`
/// must say.
#[must_use]
pub const fn host_key_type() -> &'static str {
    if cfg!(feature = "ulid-keys") {
        "ulid"
    } else if cfg!(feature = "uuid-keys") {
        "uuid"
    } else {
        "bigint"
    }
}

/// The key type in an error message: `integer`, `ULID` or `UUID`.
#[must_use]
pub(crate) const fn described() -> &'static str {
    if cfg!(feature = "ulid-keys") {
        "ULID"
    } else if cfg!(feature = "uuid-keys") {
        "UUID"
    } else {
        "integer"
    }
}

/// `key` as this build's host key, only in its canonical spelling: an integer as `5` or `"5"`
/// (never `"05"`, `"+5"`, `" 5"` or `"-5"`), a UUID in lowercase hyphenated form, a ULID all lower
/// case (what PHP's `HasUlids` stores) or all upper case, never mixed. So one model never answers to
/// many spellings.
#[must_use]
pub(crate) fn parse(key: &RefKey) -> Option<HostKey> {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        key.as_int()
    }
    #[cfg(feature = "uuid-keys")]
    {
        let RefKey::String(text) = key else {
            return None;
        };
        let parsed: HostKey = text.parse().ok()?;
        (parsed.to_string() == *text).then_some(parsed)
    }
    // `LowerUlid` reads either case and refuses mixed case.
    #[cfg(feature = "ulid-keys")]
    {
        let RefKey::String(text) = key else {
            return None;
        };
        text.parse().ok()
    }
}

/// A stored host key as the reference key a model carries.
#[must_use]
#[allow(clippy::trivially_copy_pass_by_ref)] // a reference keeps one signature for every key type
pub(crate) fn to_ref(id: &HostKey) -> RefKey {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        RefKey::Int(*id)
    }
    #[cfg(any(feature = "ulid-keys", feature = "uuid-keys"))]
    {
        RefKey::String(id.to_string())
    }
}

/// A stock adjustment's `reference_id`: an integer, or with string host keys the text of either a
/// host key or the shop's own integer order key (PHP stores both in one string column).
#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
pub type ReferenceKey = i64;
/// A stock adjustment's `reference_id` (the `uuid-keys` / `ulid-keys` features).
#[cfg(any(feature = "ulid-keys", feature = "uuid-keys"))]
pub type ReferenceKey = String;

/// `key` as a stock reference: this build's host key or, with string host keys, also a canonical
/// integer (the shop's own orders), so neither spelling of one model aliases another.
#[must_use]
pub(crate) fn reference(key: &RefKey) -> Option<ReferenceKey> {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        key.as_int()
    }
    #[cfg(any(feature = "ulid-keys", feature = "uuid-keys"))]
    {
        key.as_int()
            .map(|id| id.to_string())
            .or_else(|| parse(key).map(|id| id.to_string()))
    }
}

/// A stored stock reference as the reference key a model carries.
#[must_use]
#[allow(clippy::trivially_copy_pass_by_ref)] // a reference keeps one signature for every key type
pub(crate) fn reference_ref(id: &ReferenceKey) -> RefKey {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        RefKey::Int(*id)
    }
    #[cfg(any(feature = "ulid-keys", feature = "uuid-keys"))]
    {
        id.parse().map_or_else(|_| RefKey::String(id.clone()), RefKey::Int)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    #[test]
    fn integer_keys_are_canonical() {
        assert_eq!(parse(&RefKey::Int(7)), Some(7));
        assert_eq!(parse(&RefKey::String("7".into())), Some(7));
        for spelling in ["05", "+5", " 5", "-5", "abc", "9223372036854775808"] {
            assert_eq!(parse(&RefKey::String(spelling.into())), None, "{spelling}");
        }
        assert_eq!(to_ref(&9), RefKey::Int(9));
        assert_eq!((host_key_type(), described()), ("bigint", "integer"));
    }

    #[cfg(feature = "uuid-keys")]
    #[test]
    fn uuid_keys_are_canonical() {
        let spelled = "0193b6a2-6f1e-7c3a-9d2b-4c5e6f708192";
        let parsed = parse(&RefKey::String(spelled.into()));
        assert_eq!(parsed.map(|id| id.to_string()).as_deref(), Some(spelled));
        assert_eq!(parse(&RefKey::String(spelled.to_uppercase())), None);
        assert_eq!(parse(&RefKey::Int(5)), None);
        assert_eq!((host_key_type(), described()), ("uuid", "UUID"));
        assert_eq!(parsed.map(|id| to_ref(&id)), Some(RefKey::String(spelled.into())));
    }

    #[cfg(feature = "ulid-keys")]
    #[test]
    fn ulid_keys_are_canonical() {
        let spelled = "01hzy3m5q8v2n4k6r9t0w1x2y3";
        let parsed = parse(&RefKey::String(spelled.into()));
        assert_eq!(parsed.map(|id| id.to_string()).as_deref(), Some(spelled));
        assert_eq!(parse(&RefKey::String(spelled.to_uppercase())), parsed);
        assert_eq!(parse(&RefKey::String("01Hzy3m5q8v2n4k6r9t0w1x2y3".into())), None);
        assert_eq!(parse(&RefKey::Int(5)), None);
        assert_eq!((host_key_type(), described()), ("ulid", "ULID"));
        assert_eq!(parsed.map(|id| to_ref(&id)), Some(RefKey::String(spelled.into())));
    }

    #[test]
    fn references_take_host_keys_and_integer_orders() {
        assert_eq!(reference(&RefKey::String("05".into())), None);
        let order = reference(&RefKey::Int(5)).expect("an order key");
        assert_eq!(reference_ref(&order), RefKey::Int(5));
        if host_key_type() != "bigint" {
            let host = if host_key_type() == "uuid" {
                "0193b6a2-6f1e-7c3a-9d2b-4c5e6f708192"
            } else {
                "01hzy3m5q8v2n4k6r9t0w1x2y3"
            };
            let stored = reference(&RefKey::String(host.into())).expect("a host key");
            assert_eq!(reference_ref(&stored), RefKey::String(host.into()));
            // A UUID without its hyphens, a ULID in mixed case: neither is canonical.
            let other = if host_key_type() == "uuid" {
                host.replace('-', "")
            } else {
                "01Hzy3m5q8v2n4k6r9t0w1x2y3".to_owned()
            };
            assert_eq!(reference(&RefKey::String(other)), None);
        }
    }
}
