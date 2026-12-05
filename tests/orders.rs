//! Orders: the status machine, its events and stamps, charging (store credit first, then the
//! gateway), declines, and order numbers.

mod common;

use std::sync::{Arc, LazyLock, Mutex};

use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use money_for_rust_laravel::Money;
use package_toolkit_for_rust_laravel::async_trait;
use shops_for_rust_laravel::events::{OrderCanceled, OrderFulfilled, OrderPaid, OrderRefunded, OrderStatusChanged};
use shops_for_rust_laravel::{
    NumberGenerator, Order, PaymentGateway, PaymentResult, PendingOrder, PlaceOrderData, ShopsError, Status, shops,
};

use common::{cart, eur, variant};

// Tests run in parallel in one binary, each on its own database (so ids repeat): an order is
// tagged through its note, and each test reads only its tag's events.
type Seen = Vec<(Option<String>, String)>;

static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(Mutex::default);

fn seen(tag: &str) -> Vec<String> {
    let mut all = SEEN.lock().expect("seen");
    let (mine, others): (Vec<_>, Vec<_>) = all.drain(..).partition(|(note, _)| note.as_deref() == Some(tag));
    *all = others;
    mine.into_iter().map(|(_, event)| event).collect()
}

fn note(order: &Order, event: String) {
    SEEN.lock().expect("seen").push((order.note.clone(), event));
}

async fn tagged(tag: &'static str) -> laravel::Result<Order> {
    Order::factory()
        .state(move |order, _| order.note(Some(tag.to_owned())))
        .create()
        .await
}

fn recording() -> Application {
    common::configure()
        .with_events(|events, _config| {
            events.listen(async |e: laravel::event::Event<OrderStatusChanged>| {
                note(&e.order, format!("{}->{}", e.from, e.to));
                Ok::<(), laravel::Error>(())
            });
            events.listen(async |e: laravel::event::Event<OrderPaid>| {
                note(&e.order, "paid".to_owned());
                Ok::<(), laravel::Error>(())
            });
            events.listen(async |e: laravel::event::Event<OrderFulfilled>| {
                note(&e.order, "fulfilled".to_owned());
                Ok::<(), laravel::Error>(())
            });
            events.listen(async |e: laravel::event::Event<OrderCanceled>| {
                note(&e.order, "canceled".to_owned());
                Ok::<(), laravel::Error>(())
            });
            events.listen(async |e: laravel::event::Event<OrderRefunded>| {
                note(&e.order, "refunded".to_owned());
                Ok::<(), laravel::Error>(())
            });
        })
        .create()
}

async fn placed(stock: i64, quantity: i64) -> laravel::Result<Order> {
    let mug = variant("MUG", 500, stock).await?;
    let cart = cart().await?;
    shops().await?.cart(&cart).add(&mug, quantity).await?;
    Ok(shops().await?.cart(&cart).checkout(PlaceOrderData::new()).await?)
}

#[test]
fn the_status_machine_matches_the_php_twin() {
    assert!(Status::New.can_transition_to(Status::InProgress));
    assert!(Status::New.can_transition_to(Status::Canceled));
    assert!(!Status::New.can_transition_to(Status::Fulfilled));
    assert!(Status::Paid.can_transition_to(Status::Refunded));
    assert!(Status::Canceled.is_terminal() && Status::Refunded.is_terminal());
    assert!(!Status::Paid.is_terminal());
    assert_eq!(Status::Paid.timestamp_column(), Some("paid_at"));
    assert_eq!(Status::New.timestamp_column(), None);
    assert_eq!(Status::InProgress.as_str(), "InProgress");
    assert_eq!(Status::Refunded.allowed_transitions(), []);
}

#[laravel::test(app = recording)]
async fn a_transition_stamps_its_column_and_fires_its_events(app: Application) -> laravel::Result<()> {
    app.travel_to("2026-05-01T08:00:00Z".parse::<Timestamp>()?);
    let order = tagged("stamps").await?;
    let order = order.mark_in_progress().await?;
    assert_eq!(order.status, Status::InProgress);
    assert!(order.in_progress_at.is_some());
    let order = order.mark_paid().await?;
    assert_eq!(order.paid_at, Some("2026-05-01T08:00:00Z".parse()?));
    let order = shops().await?.order(&order).fulfil().await?;
    assert!(order.fulfilled_at.is_some());
    let order = shops().await?.order(&order).refund().await?;
    assert!(order.refunded_at.is_some());
    assert_eq!(
        seen("stamps"),
        [
            "New->InProgress",
            "InProgress->Paid",
            "paid",
            "Paid->Fulfilled",
            "fulfilled",
            "Fulfilled->Refunded",
            "refunded",
        ]
    );

    let other = tagged("canceled").await?;
    shops().await?.order(&other).cancel().await?;
    assert_eq!(seen("canceled"), ["New->Canceled", "canceled"]);
    Ok(())
}

#[laravel::test(app = recording)]
async fn an_illegal_transition_changes_nothing(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let order = Order::factory().create().await?;
    let error = shops()
        .await?
        .order(&order)
        .transition(Status::Fulfilled)
        .await
        .expect_err("illegal");
    assert_eq!(
        error.to_string(),
        "Cannot transition an order from [New] to [Fulfilled]."
    );
    assert!(matches!(error, ShopsError::IllegalStatusTransition { .. }));
    assert_eq!(order.reload().await?.status, Status::New);
    assert_eq!(seen("illegal"), [] as [String; 0]);

    let terminal = Order::factory().canceled().create().await?;
    assert!(terminal.transition_to(Status::New).await.is_err());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_transition_decided_on_a_stale_copy_is_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let order = Order::factory().create().await?;
    let stale = order.clone();
    order.cancel().await?;
    // The row is canceled; the stale copy still says New.
    let error = stale.mark_in_progress().await.expect_err("stale");
    assert_eq!(
        error.to_string(),
        "Cannot transition an order from [Canceled] to [InProgress]."
    );
    // The in-memory copy is untouched by the failure.
    assert_eq!(stale.status, Status::New);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn stock_settles_with_the_status(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let order = placed(10, 3).await?;
    let mug = shops_for_rust_laravel::ProductVariant::query()
        .filter(shops_for_rust_laravel::ProductVariant::sku.eq("MUG".to_owned()))
        .first()
        .await?
        .expect("variant");
    assert_eq!((mug.stock, mug.reserved), (10, 3));
    order.charge().await?;
    let order = order.reload().await?.mark_fulfilled().await?;
    let mug = mug.reload().await?;
    assert_eq!((mug.stock, mug.reserved), (7, 0));
    // A refund after fulfilment keeps the sale: goods come back through `returned`.
    order.refund().await?;
    assert_eq!(mug.reload().await?.stock, 7);

    let canceled = placed(5, 2).await?;
    let hat = shops_for_rust_laravel::ProductVariant::query()
        .filter(shops_for_rust_laravel::ProductVariant::id.gt(mug.id))
        .filter(shops_for_rust_laravel::ProductVariant::sku.eq("MUG".to_owned()))
        .first()
        .await?
        .expect("variant");
    assert_eq!(hat.reserved, 2);
    canceled.cancel().await?;
    assert_eq!(hat.reload().await?.reserved, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_paid_order_refunded_before_fulfilment_releases_its_reservation(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let order = placed(4, 2).await?;
    order.charge().await?;
    order.reload().await?.refund().await?;
    let mug = shops_for_rust_laravel::ProductVariant::query()
        .filter(shops_for_rust_laravel::ProductVariant::sku.eq("MUG".to_owned()))
        .first()
        .await?
        .expect("variant");
    assert_eq!((mug.stock, mug.reserved), (4, 0));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_charge_is_refused_unless_the_order_is_chargeable(app: Application) -> laravel::Result<()> {
    let _ = &app;
    for order in [
        Order::factory().paid().create().await?,
        Order::factory().fulfilled().create().await?,
        Order::factory().canceled().create().await?,
    ] {
        let error = order.charge().await.expect_err("refused");
        assert!(error.to_string().ends_with("to [Paid]."), "{error}");
    }
    let order = placed(5, 1).await?;
    assert!(order.charge().await?.successful);
    // A second charge, even from a stale copy, is refused.
    assert_eq!(
        order.charge().await.expect_err("refused").to_string(),
        "Cannot transition an order from [Paid] to [Paid]."
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_free_order_is_paid_without_the_gateway(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let order = Order::factory().create().await?;
    let result = order.charge().await?;
    assert!(result.successful);
    assert_eq!(result.amount, eur(0));
    assert_eq!(order.reload().await?.status, Status::Paid);
    Ok(())
}

struct Declining;

#[async_trait]
impl PaymentGateway for Declining {
    async fn charge(&self, order: &Order) -> Result<PaymentResult, ShopsError> {
        Ok(PaymentResult::failure(
            order.gateway_amount().await?,
            Some("Card declined".to_owned()),
        ))
    }

    async fn refund(&self, _order: &Order, amount: &Money) -> Result<PaymentResult, ShopsError> {
        Ok(PaymentResult::success(amount.clone(), None))
    }
}

fn declining() -> Application {
    common::configure_with(&[("SHOPS_ALLOW_STORE_CREDIT", "true")])
        .with_services(|app| {
            app.instance_as(Arc::new(Declining) as Arc<dyn PaymentGateway>);
        })
        .create()
}

#[laravel::test(app = declining)]
async fn a_declined_charge_rolls_everything_back(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::customer("Ada").await?;
    credits_for_rust_laravel::credits_for(common::r(&ada))
        .bucket("store_credit")
        .modify(100, None, None)
        .await?;
    let mug = variant("MUG", 500, 5).await?;
    let cart = cart().await?.set_owner(&common::r(&ada)).await?;
    shops().await?.cart(&cart).add(&mug, 1).await?;
    let order = shops().await?.cart(&cart).checkout(PlaceOrderData::new()).await?;

    let result = order.charge().await?;
    assert!(!result.successful);
    assert_eq!(result.message.as_deref(), Some("Card declined"));
    assert_eq!(result.amount, eur(400));
    let order = order.reload().await?;
    assert_eq!(order.status, Status::New);
    // The store credit taken before the gateway call is back.
    assert_eq!(order.store_credit_applied()?, None);
    let balance = credits_for_rust_laravel::credits_for(common::r(&ada))
        .bucket("store_credit")
        .balance(None)
        .await?;
    assert_eq!(balance, 100);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_null_gateway_refunds_in_full(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let order = Order::factory().create().await?;
    let refund = shops_for_rust_laravel::NullPaymentGateway
        .refund(&order, &eur(300))
        .await?;
    assert!(refund.successful);
    assert_eq!(refund.amount, eur(300));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn numbers_count_the_year_and_skip_taken_ones(app: Application) -> laravel::Result<()> {
    app.travel_to("2027-02-01T12:00:00Z".parse::<Timestamp>()?);
    let first = Order::factory().create().await?;
    assert_eq!(first.number, "27000001");
    // A trashed order still counts.
    first.trash().await?;
    let second = Order::factory().create().await?;
    assert_eq!(second.number, "27000002");
    // An explicit number is kept, and the generator steps over it.
    let explicit = create!(Order {
        number: "27000003".to_owned()
    })
    .await?;
    assert_eq!(explicit.number, "27000003");
    let next = shops_for_rust_laravel::DefaultNumberGenerator
        .generate(&PendingOrder::default())
        .await?;
    assert_eq!(next, "27000004");

    app.travel_to("2028-01-01T00:00:01Z".parse::<Timestamp>()?);
    assert_eq!(Order::factory().create().await?.number, "28000001");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_order_reads_its_trashed_state(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let order = Order::factory().create().await?;
    assert!(!order.trashed());
    let trashed = order.trash().await?;
    assert!(trashed.trashed());
    assert_eq!(Order::query().filter(Order::only_trashed()).count().await?, 1);
    assert_eq!(Order::query().filter(Order::kept()).count().await?, 0);
    assert!(Order::find_by_number(&order.number).await?.is_none());
    Ok(())
}
