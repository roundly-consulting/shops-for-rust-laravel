//! The catalog: shops, products with default variants and options, categories, slugs, publishing,
//! soft deletes, images, reviews and the spec sheet.

mod common;

use attributes_for_rust_laravel::{AttributeDefinition, HasAttributes};
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use media_library_for_rust_laravel::HasMedia;
use media_library_for_rust_laravel::data::AddMedia;
use shops_for_rust_laravel::{
    CATALOG_IMAGE_MIME_TYPES, Category, CurrentShop, Product, ProductOption, ProductVariant, Shop,
    ShopsServiceProvider, TaxRate, Translations,
};

use common::eur;

fn en(value: &str) -> Translations {
    Translations::single("en", value)
}

#[laravel::test(app = common::create)]
async fn a_product_gets_a_default_variant_with_a_stable_sku(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let product = create!(Product {
        name: Translations::from_pairs([("en", "Oak Chair"), ("sk", "Stolička")])
    })
    .await?;
    let variant = product.default_variant().await?.expect("default");
    assert_eq!(variant.sku, "OAK-CHAIR-DEFAULT");
    assert_eq!(product.default_variant_sku(), "OAK-CHAIR-DEFAULT");
    assert_eq!(variant.price()?, eur(0));
    assert_eq!(variant.display_name().await?, "Oak Chair");
    assert_eq!(variant.product().await?.map(|owner| owner.id), Some(product.id));
    assert_eq!(product.price().await?, eur(0));
    assert_eq!(product.catalog_currency().await?.code(), "EUR");
    // Ensuring again adds nothing.
    product.ensure_default_variant().await?;
    assert_eq!(product.variants().await?.len(), 1);
    assert_eq!(product.name_in("sk").as_deref(), Some("Stolička"));
    assert_eq!(product.localized_name().as_deref(), Some("Oak Chair"));
    assert_eq!(product.localized_slug().as_deref(), Some("oak-chair"));
    assert_eq!(product.model_ref().kind, "product");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn options_pick_a_variant(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let shirt = create!(Product { name: en("Shirt") }).await?;
    let size = create!(ProductOption {
        product_id: shirt.id,
        name: "Size".to_owned()
    })
    .await?;
    let s = size.add_value("S", 1).await?;
    let m = size.add_value("M", 2).await?;
    let small = ProductVariant::factory()
        .with_eur_price(1000)
        .state({
            let id = shirt.id;
            move |variant, _| variant.product_id(id)
        })
        .create()
        .await?;
    small.attach_option_values(&[s.id]).await?;
    assert_eq!(
        shirt.variant_for(&[s.id]).await?.map(|variant| variant.id),
        Some(small.id)
    );
    assert!(shirt.variant_for(&[m.id]).await?.is_none());
    assert_eq!(small.option_values().await?.len(), 1);
    assert_eq!(s.variants().await?.len(), 1);
    assert_eq!(s.option().await?.map(|option| option.id), Some(size.id));
    assert_eq!(size.product().await?.map(|product| product.id), Some(shirt.id));
    assert_eq!(size.values().await?.len(), 2);
    small.detach_option_values(&[s.id]).await?;
    assert!(small.option_values().await?.is_empty());

    let m = m.trash().await?;
    assert_eq!(size.values().await?.len(), 1);
    m.restore().await?;
    let size = size.trash().await?;
    assert!(shirt.options().await?.is_empty());
    size.restore().await?;
    assert_eq!(shirt.options().await?.len(), 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn slugs_are_unique_per_shop_and_found_by_locale(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let main = create!(Shop {
        name: Translations::from_pairs([("en", "Main"), ("sk", "Hlavný")])
    })
    .await?;
    let outlet = create!(Shop { name: en("Outlet") }).await?;
    assert_eq!(
        Shop::find_by_slug("hlavny", Some("sk")).await?.map(|shop| shop.id),
        Some(main.id)
    );
    assert_eq!(
        Shop::find_by_slug("main", None).await?.map(|shop| shop.id),
        Some(main.id)
    );
    assert_eq!(main.slug_in("sk").as_deref(), Some("hlavny"));
    assert_eq!(main.localized_name().as_deref(), Some("Main"));
    assert_eq!(main.name_in("sk").as_deref(), Some("Hlavný"));
    assert_eq!(main.localized_slug().as_deref(), Some("main"));

    let a = create!(Product {
        shop_id: Some(main.id),
        name: en("Lamp")
    })
    .await?;
    let b = create!(Product {
        shop_id: Some(main.id),
        name: en("Lamp")
    })
    .await?;
    let c = create!(Product {
        shop_id: Some(outlet.id),
        name: en("Lamp")
    })
    .await?;
    assert_eq!(
        [a.slug_in("en"), b.slug_in("en"), c.slug_in("en")],
        [
            Some("lamp".to_owned()),
            Some("lamp-2".to_owned()),
            Some("lamp".to_owned())
        ]
    );
    assert_eq!(
        Product::find_by_slug(Some(outlet.id), "lamp", None)
            .await?
            .map(|found| found.id),
        Some(c.id)
    );
    assert_eq!(
        Product::find_by_slug(Some(main.id), "lamp-2", Some("en"))
            .await?
            .map(|found| found.id),
        Some(b.id)
    );
    assert_eq!(main.products().await?.len(), 2);

    let category = create!(Category {
        shop_id: Some(main.id),
        name: en("Lights")
    })
    .await?;
    assert_eq!(
        Category::find_by_slug(Some(main.id), "lights", None)
            .await?
            .map(|found| found.id),
        Some(category.id)
    );
    assert!(Category::find_by_slug(Some(outlet.id), "lights", None).await?.is_none());
    assert_eq!(category.shop().await?.map(|shop| shop.id), Some(main.id));
    assert_eq!(main.categories().await?.len(), 1);
    a.attach_categories(&[category.id]).await?;
    b.sync_categories(&[category.id]).await?;
    assert_eq!(category.products().await?.len(), 2);
    b.detach_categories(&[category.id]).await?;
    assert_eq!(category.products().await?.len(), 1);
    assert_eq!(a.categories().await?.len(), 1);
    assert_eq!(category.localized_name().as_deref(), Some("Lights"));
    assert_eq!(category.name_in("sk").as_deref(), Some("Lights"));
    assert_eq!(category.localized_slug().as_deref(), Some("lights"));
    assert_eq!(category.slug_in("en").as_deref(), Some("lights"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn publishing_and_soft_deletes_filter_reads(app: Application) -> laravel::Result<()> {
    app.travel_to("2026-06-01T12:00:00Z".parse::<Timestamp>()?);
    let live = Product::factory().published().create().await?;
    let draft = Product::factory().unpublished().create().await?;
    let later = create!(Product {
        name: en("Later"),
        published_at: Some(laravel::now().timestamp() + SignedDuration::from_hours(1)),
    })
    .await?;
    assert!(live.is_published() && !draft.is_published() && !later.is_published());
    assert_eq!(Product::query().filter(Product::published()).count().await?, 1);
    assert_eq!(Product::query().filter(Product::unpublished()).count().await?, 2);

    let category = Category::factory().published().create().await?;
    assert!(category.is_published());
    let hidden = Category::factory().unpublished().create().await?;
    assert!(!hidden.is_published());
    assert_eq!(Category::query().filter(Category::published()).count().await?, 1);
    assert_eq!(Category::query().filter(Category::unpublished()).count().await?, 1);
    assert!(category.localized_description().is_some());
    assert!(category.description_in("en").is_some());

    let live = live.trash().await?;
    assert!(live.trashed());
    assert_eq!(Product::query().filter(Product::kept()).count().await?, 2);
    assert_eq!(Product::query().filter(Product::only_trashed()).count().await?, 1);
    assert!(!live.restore().await?.trashed());
    let category = category.trash().await?;
    assert!(category.trashed());
    assert_eq!(Category::query().filter(Category::only_trashed()).count().await?, 1);
    category.restore().await?;
    assert_eq!(Category::query().filter(Category::kept()).count().await?, 2);

    let shop = Shop::factory().create().await?.trash().await?;
    assert!(shop.trashed());
    assert_eq!(Shop::query().filter(Shop::only_trashed()).count().await?, 1);
    assert!(!shop.restore().await?.trashed());
    assert_eq!(Shop::query().filter(Shop::kept()).count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_current_shop_fills_new_rows(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let shop = Shop::factory().currency("USD").create().await?;
    assert!(CurrentShop::id().await.is_none());
    let product = CurrentShop::run(&shop, async { create!(Product { name: en("Scoped") }).await }).await?;
    assert_eq!(product.shop_id, Some(shop.id));
    assert_eq!(product.catalog_currency().await?.code(), "USD");
    assert!(CurrentShop::id().await.is_none());

    CurrentShop::set_id(shop.id).await;
    assert_eq!(CurrentShop::get().await?.map(|found| found.id), Some(shop.id));
    assert_eq!(Shop::current().await?.map(|found| found.id), Some(shop.id));
    let category = create!(Category { name: en("Scoped") }).await?;
    assert_eq!(category.shop_id, Some(shop.id));
    let cart = common::cart().await?;
    assert_eq!(cart.shop_id, Some(shop.id));
    assert_eq!(cart.shop().await?.map(|found| found.id), Some(shop.id));

    // Nested runs restore the outer shop.
    let other = Shop::factory().create().await?;
    let inner = CurrentShop::run_id(other.id, async { CurrentShop::id().await }).await;
    assert_eq!(inner, Some(other.id));
    assert_eq!(CurrentShop::id().await, Some(shop.id));
    CurrentShop::forget().await;
    assert!(CurrentShop::get().await?.is_none());
    CurrentShop::set(&other).await;
    assert_eq!(CurrentShop::id().await, Some(other.id));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_api_handle_binds_the_current_shop(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let current = shops_for_rust_laravel::shops().await?.current();
    let shop = Shop::factory().create().await?;
    let other = Shop::factory().create().await?;

    current.set(&shop).await;
    assert_eq!(current.id().await, Some(shop.id));
    assert_eq!(CurrentShop::id().await, Some(shop.id), "one binding, two spellings");
    assert_eq!(
        current.run_id(other.id, async { current.id().await }).await,
        Some(other.id)
    );
    assert_eq!(
        current.run(&other, async { CurrentShop::id().await }).await,
        Some(other.id)
    );
    current.forget().await;
    current.set_id(other.id).await;
    assert_eq!(current.get().await?.map(|found| found.id), Some(other.id));
    current.forget().await;
    assert!(current.get().await?.is_none());
    Ok(())
}

#[tokio::test]
async fn the_current_shop_is_empty_outside_an_application() {
    assert!(CurrentShop::id().await.is_none());
    CurrentShop::set_id(5).await;
    assert!(CurrentShop::id().await.is_none());
}

#[laravel::test(app = common::create)]
async fn tax_rates_belong_to_a_shop(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let shop = Shop::factory().create().await?;
    let rate = TaxRate::factory()
        .default()
        .reduced()
        .for_country(" de ")
        .for_shop(shop.id)
        .create()
        .await?;
    assert_eq!(rate.country.as_deref(), Some("DE"));
    assert_eq!(rate.shop().await?.map(|found| found.id), Some(shop.id));
    let value = rate.to_value();
    assert_eq!(
        (value.tax_class.as_str(), value.country.as_deref()),
        ("reduced", Some("DE"))
    );
    assert_eq!(shop.tax_rates().await?.len(), 1);
    assert_eq!(TaxRate::normalize(Some("  ")), None);
    assert_eq!(TaxRate::normalize(Some("sk")).as_deref(), Some("SK"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn images_fall_back_to_the_original_and_to_nothing(app: Application) -> laravel::Result<()> {
    let _ = &app;
    storage::fake("public")?;
    let product = Product::factory().create().await?;
    assert_eq!(product.featured_image_url("thumb").await?, "");
    assert_eq!(product.seo_image_url("thumb").await?, "");
    assert!(product.featured_image().await?.is_none());
    assert_eq!(product.gallery_urls("thumb").await?, [] as [std::string::String; 0]);

    product
        .add_media(AddMedia::from_bytes(common::png(40, 30), "chair.png").to_bucket("featured"))
        .await?;
    product
        .add_media(AddMedia::from_bytes(common::png(41, 30), "side.png").to_bucket("gallery"))
        .await?;
    let featured = product.featured_image_url("missing-variant").await?;
    assert!(featured.contains("chair"), "{featured}");
    assert_eq!(product.seo_image_url("missing-variant").await?, featured);
    assert_eq!(product.gallery_images().await?.len(), 1);
    assert_eq!(product.gallery_urls("x").await?.len(), 1);

    let variant = product.default_variant().await?.expect("default");
    assert_eq!(variant.variant_image_url("x").await?, "");
    variant
        .add_media(AddMedia::from_bytes(common::png(10, 10), "red.png").to_bucket("gallery"))
        .await?;
    assert_eq!(variant.variant_images().await?.len(), 1);
    assert!(variant.variant_image_url("x").await?.contains("red"));
    assert_eq!(variant.variant_image_urls("x").await?.len(), 1);

    let category = Category::factory().create().await?;
    assert_eq!(category.banner_url("x").await?, "");
    category
        .add_media(AddMedia::from_bytes(common::png(12, 10), "banner.png").to_bucket("banner"))
        .await?;
    assert!(category.banner().await?.is_some());
    let banner = category.banner_url("x").await?;
    assert!(banner.contains("banner"), "{banner}");

    // A file that isn't a catalog image is refused.
    let refused = product
        .add_media(AddMedia::from_bytes(b"plain".to_vec(), "notes.txt").to_bucket("featured"))
        .await;
    assert!(refused.is_err());
    assert!(CATALOG_IMAGE_MIME_TYPES.contains(&"image/png"));
    Ok(())
}

#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
fn verifying() -> Application {
    common::create_with(&[("SHOPS_VERIFIED_PURCHASE_RESOLVER", "database")])
}

// Reviews key the (integer) product and the customer author with one type, so a string-keyed
// customer can't review in these builds.
#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
#[laravel::test(app = common::create)]
async fn reviews_are_unverified_with_the_null_resolver(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::customer("Ada").await?;
    let product = Product::factory().create().await?;
    let review = product
        .review(common::r(&ada))
        .await?
        .rating(5)
        .content("Great")
        .create()
        .await?;
    assert!(!review.verified);
    Ok(())
}

// Reviews key the (integer) product and the customer author with one type, so a string-keyed
// customer can't review in these builds.
#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
#[laravel::test(app = verifying)]
async fn reviews_of_bought_products_are_verified(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::customer("Ada").await?;
    let mug = common::variant("MUG", 500, 5).await?;
    let product = mug.product().await?.expect("product");
    assert!(
        !product
            .review(common::r(&ada))
            .await?
            .rating(4)
            .create()
            .await?
            .verified
    );

    let cart = common::cart().await?.set_owner(&common::r(&ada)).await?;
    shops_for_rust_laravel::shops().await?.cart(&cart).add(&mug, 1).await?;
    let order = shops_for_rust_laravel::shops()
        .await?
        .cart(&cart)
        .checkout(shops_for_rust_laravel::PlaceOrderData::new())
        .await?;
    order.charge().await?;
    order.reload().await?.mark_fulfilled().await?;
    let other = common::customer("Other").await?;
    assert!(
        product
            .review(common::r(&ada))
            .await?
            .rating(5)
            .create()
            .await?
            .verified
    );
    assert!(
        !product
            .review(common::r(&other))
            .await?
            .rating(5)
            .create()
            .await?
            .verified
    );
    Ok(())
}

fn spec_sheet() -> Application {
    common::base(&[])
        .with_providers(|providers| {
            providers.add(ShopsServiceProvider::new().product_attribute(AttributeDefinition::new(
                "material",
                attributes_for_rust_laravel::AttributeType::String,
            )));
        })
        .create()
}

#[laravel::test(app = spec_sheet)]
async fn products_carry_the_spec_sheet(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let product = Product::factory().create().await?;
    assert_eq!(Product::attribute_definitions().len(), 1);
    product.attach_attribute("material", "oak").await?;
    assert!(product.has_attribute("material").await?);
    Ok(())
}

/// What the job saw.
#[derive(Debug, PartialEq)]
enum Seen {
    NotRun,
    Shop(Option<i64>),
}

static SEEN_IN_JOB: std::sync::Mutex<Seen> = std::sync::Mutex::new(Seen::NotRun);

#[derive(laravel::queue::Queueable)]
struct ReadCurrentShop {
    marker: i64,
}

#[laravel::queue::job]
impl ReadCurrentShop {
    async fn handle(self) -> laravel::Result<()> {
        let _ = self.marker;
        *SEEN_IN_JOB.lock().expect("seen") = Seen::Shop(CurrentShop::id().await);
        Ok(())
    }
}

#[laravel::test(app = common::create)]
async fn the_current_shop_never_reaches_a_queued_job(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let shop = Shop::factory().create().await?;
    CurrentShop::set(&shop).await;
    ReadCurrentShop { marker: 1 }.dispatch().await?;
    assert_eq!(*SEEN_IN_JOB.lock().expect("seen"), Seen::Shop(None));
    assert_eq!(CurrentShop::id().await, Some(shop.id));
    Ok(())
}
