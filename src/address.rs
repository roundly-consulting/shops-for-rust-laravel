//! The order address snapshot (the PHP `Address` DTO + `AddressCast`) and the address book that
//! maps a customer's saved addresses onto it.

use addresses_for_rust_laravel::AddressBook as SavedAddresses;
use addresses_for_rust_laravel::models::Address as SavedAddress;
use addresses_for_rust_laravel::types::AddressType;
use laravel::db;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::ShopsConfig;
use crate::error::ShopsError;

/// A postal address as an order stores it (a JSON column, in the PHP key order:
/// `name, street, city, postal_code, country_iso, company, phone, email`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, db::Json)]
#[serde(default)]
pub struct Address {
    /// The addressee.
    pub name: String,
    /// The street line.
    pub street: String,
    /// The city.
    pub city: String,
    /// The postal code.
    pub postal_code: String,
    /// The ISO 3166-1 alpha-2 country.
    pub country_iso: String,
    /// The company.
    pub company: Option<String>,
    /// The phone number.
    pub phone: Option<String>,
    /// The e-mail address.
    pub email: Option<String>,
}

impl Address {
    /// An address without the optional company, phone and e-mail.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        street: impl Into<String>,
        city: impl Into<String>,
        postal_code: impl Into<String>,
        country_iso: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            street: street.into(),
            city: city.into(),
            postal_code: postal_code.into(),
            country_iso: country_iso.into(),
            company: None,
            phone: None,
            email: None,
        }
    }

    /// With a company.
    #[must_use]
    pub fn company(mut self, company: impl Into<String>) -> Self {
        self.company = Some(company.into());
        self
    }

    /// With a phone number.
    #[must_use]
    pub fn phone(mut self, phone: impl Into<String>) -> Self {
        self.phone = Some(phone.into());
        self
    }

    /// With an e-mail address.
    #[must_use]
    pub fn email(mut self, email: impl Into<String>) -> Self {
        self.email = Some(email.into());
        self
    }
}

/// An order's billing and shipping addresses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrderAddresses {
    /// Where the invoice goes.
    pub billing: Option<Address>,
    /// Where the goods go.
    pub shipping: Option<Address>,
}

/// A customer's saved addresses (the addresses package), mapped to order address snapshots.
#[derive(Clone, Copy, Debug, Default)]
pub struct AddressBook;

impl AddressBook {
    /// The customer's primary shipping and billing addresses. Without a billing address, the
    /// shipping one is copied when `billing_same_as_shipping` (default:
    /// `SHOPS_BILLING_SAME_AS_SHIPPING`) says so.
    ///
    /// # Errors
    ///
    /// The addresses package's error.
    pub async fn defaults(
        &self,
        customer: &ModelRef,
        billing_same_as_shipping: Option<bool>,
    ) -> Result<OrderAddresses, ShopsError> {
        let same = billing_same_as_shipping.unwrap_or_else(|| ShopsConfig::current().billing_same_as_shipping);
        let book = SavedAddresses::new(customer.clone());
        let shipping = book
            .primary_of(AddressType::Shipping.as_str())
            .await?
            .map(|saved| Self::map(&saved));
        let mut billing = book
            .primary_of(AddressType::Billing.as_str())
            .await?
            .map(|saved| Self::map(&saved));
        if billing.is_none() && same {
            billing.clone_from(&shipping);
        }
        Ok(OrderAddresses { billing, shipping })
    }

    /// A saved address as an order snapshot; company, phone and e-mail come from its meta.
    #[must_use]
    pub fn map(saved: &SavedAddress) -> Address {
        let meta = |key: &str| -> Option<String> {
            match saved.meta.as_ref()?.get(key)? {
                Value::String(text) if !text.is_empty() => Some(text.clone()),
                _ => None,
            }
        };
        Address {
            name: saved.name.clone().unwrap_or_default(),
            street: saved.street.clone().unwrap_or_default(),
            city: saved.city.clone().unwrap_or_default(),
            postal_code: saved.postal_code.clone().unwrap_or_default(),
            country_iso: saved.country_iso.clone().unwrap_or_default(),
            company: meta("company"),
            phone: meta("phone"),
            email: meta("email"),
        }
    }
}
