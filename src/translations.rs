//! The translatable columns (`name`, `slug`, `description`): a locale map kept in its stored order,
//! like the PHP array the twin's `HasTranslations` casts.

use std::fmt;

use laravel::db;
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};
use serde_json::Value;
use sluggable_for_rust_laravel::{LocaleMap, LocaleMapValue};

/// A locale map (`{"en": "Summer Sale", "sk": "Letný výpredaj"}`) in its stored order. A locale may
/// hold `null` (the PHP twin's `setTranslation($locale, null)`); an empty map is stored as `[]`, as
/// PHP's `json_encode([])` writes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, db::Json)]
pub struct Translations(Vec<(String, Option<String>)>);

impl Translations {
    /// An empty map.
    #[must_use]
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    /// A map holding `value` under `locale`.
    #[must_use]
    pub fn single(locale: impl Into<String>, value: impl Into<String>) -> Self {
        Self(vec![(locale.into(), Some(value.into()))])
    }

    /// A map from `(locale, value)` pairs, in order (a later pair replaces an earlier one in place).
    #[must_use]
    pub fn from_pairs<K: Into<String>, V: Into<String>>(pairs: impl IntoIterator<Item = (K, V)>) -> Self {
        let mut map = Self::new();
        for (locale, value) in pairs {
            map.set(locale, Some(value.into()));
        }
        map
    }

    /// The value stored under `locale` (none for a missing or `null` entry).
    #[must_use]
    pub fn get(&self, locale: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(key, _)| key == locale)
            .and_then(|(_, value)| value.as_deref())
    }

    /// Whether `locale` holds a value (the PHP `hasTranslation`).
    #[must_use]
    pub fn has(&self, locale: &str) -> bool {
        self.get(locale).is_some()
    }

    /// The translation for `locale`, else `fallback`'s, else none (the PHP `getTranslation`).
    #[must_use]
    pub fn translate(&self, locale: &str, fallback: Option<&str>) -> Option<&str> {
        self.get(locale)
            .or_else(|| fallback.and_then(|fallback| self.get(fallback)))
    }

    /// Stores `value` under `locale`: in place when the locale is there, else at the end.
    pub fn set(&mut self, locale: impl Into<String>, value: Option<String>) {
        let locale = locale.into();
        match self.0.iter_mut().find(|(key, _)| *key == locale) {
            Some(entry) => entry.1 = value,
            None => self.0.push((locale, value)),
        }
    }

    /// The map with `value` under `locale`.
    #[must_use]
    pub fn with(mut self, locale: impl Into<String>, value: impl Into<String>) -> Self {
        self.set(locale, Some(value.into()));
        self
    }

    /// Removes `locale` (the PHP `forgetTranslation`).
    pub fn forget(&mut self, locale: &str) {
        self.0.retain(|(key, _)| key != locale);
    }

    /// Whether the map has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The entries, in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, Option<&str>)> {
        self.0.iter().map(|(key, value)| (key.as_str(), value.as_deref()))
    }

    /// The map as a JSON object, in order.
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::Object(
            self.0
                .iter()
                .map(|(key, value)| (key.clone(), value.clone().map_or(Value::Null, Value::String)))
                .collect(),
        )
    }
}

impl Serialize for Translations {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0.is_empty() {
            return serializer.serialize_seq(Some(0)).and_then(SerializeSeq::end);
        }
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in &self.0 {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for Translations {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TranslationsVisitor;

        impl<'de> Visitor<'de> for TranslationsVisitor {
            type Value = Translations;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object of translations")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Translations, A::Error> {
                let mut map = Translations::new();
                while let Some((key, value)) = access.next_entry::<String, Value>()? {
                    if let Some(value) = readable(&value) {
                        map.set(key, value);
                    }
                }
                Ok(map)
            }

            // A JSON list decodes to a PHP list, whose keys are its indexes.
            fn visit_seq<A: SeqAccess<'de>>(self, mut access: A) -> Result<Translations, A::Error> {
                let mut map = Translations::new();
                let mut index = 0_usize;
                while let Some(value) = access.next_element::<Value>()? {
                    if let Some(value) = readable(&value) {
                        map.set(index.to_string(), value);
                    }
                    index += 1;
                }
                Ok(map)
            }

            fn visit_unit<E>(self) -> Result<Translations, E> {
                Ok(Translations::new())
            }
        }

        deserializer.deserialize_any(TranslationsVisitor)
    }
}

// Some(None) is a stored `null`; None an entry PHP would not read as text.
#[allow(clippy::option_option)]
/// A stored entry as the PHP twin reads it: a string, `null`, or a number printed as PHP does.
fn readable(value: &Value) -> Option<Option<String>> {
    match value {
        Value::Null => Some(None),
        Value::String(text) => Some(Some(text.clone())),
        Value::Number(number) => Some(Some(number.to_string())),
        Value::Bool(flag) => Some(Some(if *flag { "1".to_owned() } else { String::new() })),
        _ => None,
    }
}

/// Sluggable reads and writes the `slug` and `name` columns through this seam.
impl LocaleMapValue for Translations {
    fn to_locale_map(&self) -> LocaleMap {
        self.0
            .iter()
            .filter_map(|(key, value)| value.clone().map(|value| (key.clone(), value)))
            .collect()
    }

    fn from_locale_map(map: LocaleMap) -> Self {
        Self(map.into_iter().map(|(key, value)| (key, Some(value))).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_keeps_the_stored_order_and_nulls() {
        let map: Translations = serde_json::from_str(r#"{"sk":"Ahoj","en":null,"de":5,"x":[1]}"#).unwrap();
        assert_eq!(
            serde_json::to_string(&map).unwrap(),
            r#"{"sk":"Ahoj","en":null,"de":"5"}"#
        );
        assert_eq!(map.translate("en", None), None);
        assert_eq!(map.translate("de", None), Some("5"));
        assert_eq!(map.translate("fr", Some("sk")), Some("Ahoj"));
        assert!(!map.has("en"));
        let empty: Translations = serde_json::from_str("[]").unwrap();
        assert_eq!(serde_json::to_string(&empty).unwrap(), "[]");
        let list: Translations = serde_json::from_str(r#"["a"]"#).unwrap();
        assert_eq!(list.get("0"), Some("a"));
    }

    #[test]
    fn it_sets_in_place_and_forgets() {
        let mut map = Translations::from_pairs([("en", "A"), ("sk", "B")]);
        map.set("en", Some("C".to_owned()));
        map.forget("sk");
        assert_eq!(map.to_value(), serde_json::json!({"en": "C"}));
        assert_eq!(Translations::single("en", "x").with("de", "y").iter().count(), 2);
        assert_eq!(map.to_locale_map().len(), 1);
        assert_eq!(Translations::from_locale_map(map.to_locale_map()), map);
        assert!(Translations::new().is_empty());
    }
}
