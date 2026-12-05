//! The package's events, with the PHP twin's names and fields. Dispatched inside the action's
//! transaction, so (like the PHP `ShouldDispatchAfterCommit`) their listeners run once it commits
//! and never for a move that rolled back.

use laravel::event::Event;

use crate::enums::Status;
use crate::models::{Order, ProductVariant, StockAdjustment};

macro_rules! order_event {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Event)]
        pub struct $name {
            /// The order, as saved.
            pub order: Order,
        }
    };
}

order_event!(
    /// Checkout placed an order (with its lines, reservation, coupon and shipping snapshotted).
    OrderPlaced
);
order_event!(
    /// An order was paid.
    OrderPaid
);
order_event!(
    /// An order was fulfilled: its reservation became a sale.
    OrderFulfilled
);
order_event!(
    /// An order was canceled: its reservation and store credit came back.
    OrderCanceled
);
order_event!(
    /// An order was refunded (with `SHOPS_REFUND_TO_STORE_CREDIT`, its total goes back as store
    /// credit).
    OrderRefunded
);

/// An order moved from one status to another.
#[derive(Debug, Clone, Event)]
pub struct OrderStatusChanged {
    /// The order, as saved.
    pub order: Order,
    /// The status it left.
    pub from: Status,
    /// The status it entered.
    pub to: Status,
}

/// A variant's stock changed: the ledger row says how and why.
#[derive(Debug, Clone, Event)]
pub struct StockAdjusted {
    /// The variant, with its stock as adjusted.
    pub variant: ProductVariant,
    /// The ledger row.
    pub adjustment: StockAdjustment,
}

/// An adjustment took a tracked variant's available stock from above the low-stock threshold to
/// at or below it.
#[derive(Debug, Clone, Event)]
pub struct StockRanLow {
    /// The variant, with its stock as adjusted.
    pub variant: ProductVariant,
    /// The threshold it crossed.
    pub threshold: i64,
}
