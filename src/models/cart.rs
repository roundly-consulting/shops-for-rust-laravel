use laravel::db::{Condition, col};
use laravel::model::{Draft, Faker, Hooks, IntoCreate, create, factory, model, update};
use laravel::time::Timestamp;
use money_for_rust_laravel::{Currency, Money};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::ShopsError;
use crate::models::{CartItem, ProductVariant, Shop, now};
use crate::pricing::{Price, PriceLine};

/// A shopping cart: an optional owner (none: a guest, found by `token`), a currency, an optional
/// coupon code and its lines. Change it through [`shops().cart(..)`](crate::CartHandle).
///
/// Soft-deleted like the PHP twin's; filter [`Cart::kept`] in your own queries.
#[model(morph = "cart", hooks)]
#[derive(PartialEq)]
pub struct Cart {
    /// The key.
    pub id: i64,
    /// The owning shop (filled from [`CurrentShop`](crate::CurrentShop) when not given).
    pub shop_id: Option<i64>,
    /// The owner's morph name.
    pub owner_type: Option<String>,
    /// The owner's key ([`HostKey`](crate::HostKey)).
    pub owner_id: Option<crate::HostKey>,
    /// A guest cart's token.
    pub token: Option<String>,
    /// The currency every line is priced in.
    pub currency: String,
    /// The coupon code the cart is priced with.
    pub coupon_code: Option<String>,
    /// Created.
    pub created_at: Option<Timestamp>,
    /// Updated.
    pub updated_at: Option<Timestamp>,
    /// Soft-deleted.
    pub deleted_at: Option<Timestamp>,
}

impl Hooks for Cart {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        super::fill_shop(draft, Self::shop_id).await;
        Ok(())
    }
}

impl Cart {
    /// Rows that aren't soft-deleted.
    #[must_use]
    pub fn kept() -> Condition {
        col("carts.deleted_at").is_null()
    }

    /// Owned by the shop with key `shop`.
    #[must_use]
    pub fn for_shop(shop: i64) -> Condition {
        Self::shop_id.eq(Some(shop))
    }

    /// The cart's currency.
    ///
    /// # Errors
    ///
    /// A currency code the money library doesn't know.
    pub fn money_currency(&self) -> Result<Currency, ShopsError> {
        Ok(Currency::of(&self.currency)?)
    }

    /// The owner, when it has one.
    #[must_use]
    pub fn owner(&self) -> Option<ModelRef> {
        match (&self.owner_type, &self.owner_id) {
            (Some(kind), Some(id)) => Some(ModelRef::new(kind.clone(), crate::keys::to_ref(id))),
            _ => None,
        }
    }

    /// Whether nobody owns it.
    #[must_use]
    pub const fn is_guest(&self) -> bool {
        self.owner_id.is_none()
    }

    /// Gives the cart to `owner`; the cart as saved.
    ///
    /// # Errors
    ///
    /// [`ShopsError::UnsupportedKey`] for a key this build doesn't store, or a database error.
    pub async fn set_owner(&self, owner: &ModelRef) -> Result<Self, ShopsError> {
        let (owner_type, owner_id) = crate::support::morph(owner)?;
        let mut saved = self.clone();
        update!(saved {
            owner_type: Some(owner_type),
            owner_id: Some(owner_id),
        })
        .await?;
        Ok(saved)
    }

    /// Prices the cart with `coupon_code` (the PHP `$cart->coupon_code = ..; save()`); the cart
    /// as saved.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn set_coupon_code(&self, coupon_code: Option<&str>) -> Result<Self, ShopsError> {
        let mut saved = self.clone();
        update!(saved {
            coupon_code: coupon_code.map(str::to_owned),
        })
        .await?;
        Ok(saved)
    }

    /// The (kept) shop, if any.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn shop(&self) -> Result<Option<Shop>, ShopsError> {
        super::product::shop_of(self.shop_id).await
    }

    /// The (kept) lines, by id.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn items(&self) -> Result<Vec<CartItem>, ShopsError> {
        Ok(CartItem::query()
            .filter(CartItem::cart_id.eq(self.id) & CartItem::kept())
            .order_by(CartItem::id.asc())
            .get()
            .await?)
    }

    /// Adds `quantity` of `variant` (the same as `shops().cart(&cart).add(..)`).
    ///
    /// # Errors
    ///
    /// As [`ShopsApi::add_to_cart`](crate::ShopsApi::add_to_cart).
    pub async fn add(&self, variant: &ProductVariant, quantity: i64) -> Result<CartItem, ShopsError> {
        crate::shops().await?.add_to_cart(self, variant, quantity).await
    }

    /// The goods subtotal before any discount.
    ///
    /// # Errors
    ///
    /// A database or money error.
    pub async fn subtotal(&self) -> Result<Money, ShopsError> {
        self.price(None).await?.subtotal()
    }

    /// The cart's price, with `coupon_code` (default: the cart's own) resolved through the bound
    /// [`DiscountResolver`](crate::DiscountResolver) without recording a redemption.
    ///
    /// # Errors
    ///
    /// A database or money error.
    pub async fn price(&self, coupon_code: Option<&str>) -> Result<Price, ShopsError> {
        let mut lines = Vec::new();
        for item in self.items().await? {
            lines.push(PriceLine::new(item.price()?, item.quantity)?.tax_class(item.tax_class.clone()));
        }
        let currency = self.money_currency()?;
        let shop = self.shop().await?;
        let price_type = crate::ShopsConfig::current().price_type();
        let base = Price::new(lines.clone(), Money::zero(&currency)?, price_type)
            .currency(currency.clone())
            .shop(shop.clone());
        let code = coupon_code.or(self.coupon_code.as_deref()).unwrap_or_default();
        if code.is_empty() {
            return base.resolve().await;
        }
        let base = base.resolve().await?;
        let result = crate::services::discount_resolver()
            .await?
            .resolve(code, &base.subtotal()?)
            .await?;
        Price::new(lines, Money::zero(&currency)?, price_type)
            .discount(Some(result.discount))
            .free_shipping(result.free_shipping)
            .currency(currency)
            .shop(shop)
            .resolve()
            .await
    }

    /// The cart as stored now.
    ///
    /// # Errors
    ///
    /// A database error, or [`ShopsError::NotFound`] when the row is gone.
    pub async fn reload(&self) -> Result<Self, ShopsError> {
        Self::query()
            .filter(Self::id.eq(self.id))
            .first()
            .await?
            .ok_or(ShopsError::NotFound {
                model: "cart",
                key: self.id,
            })
    }

    /// Soft-deletes the cart; the cart as saved.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn trash(&self) -> Result<Self, ShopsError> {
        let mut saved = self.clone();
        update!(saved {
            deleted_at: Some(now())
        })
        .await?;
        Ok(saved)
    }
}

/// Soft deletes, as the PHP twin's `SoftDeletes`.
impl Cart {
    /// Restores a soft-deleted cart; the cart as saved.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn restore(&self) -> Result<Self, crate::error::ShopsError> {
        let mut saved = self.clone();
        laravel::model::update!(saved { deleted_at: None }).await?;
        Ok(saved)
    }
}

/// Builds guest carts: a random token, EUR.
#[factory(Cart)]
pub struct CartFactory;

impl CartFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Cart> {
        let token = Some(format!(
            "cart-{}-{}",
            fake.number(100_000..=999_999),
            fake.number(100_000..=999_999)
        ));
        create!(Cart {
            token,
            currency: "EUR".to_owned(),
        })
    }

    /// In the shop with key `shop`.
    #[must_use]
    pub fn for_shop(self, shop: i64) -> Self {
        self.state(move |cart, _| cart.shop_id(Some(shop)))
    }
}
