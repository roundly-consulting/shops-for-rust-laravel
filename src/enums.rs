//! The package's closed sets, with the PHP twin's values.

use enums_for_rust_laravel::Helpers;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

/// Where an order is in its lifecycle (stored as `New`, `InProgress`, …, as PHP's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Enum, Helpers)]
pub enum Status {
    /// Placed, not yet handled.
    #[default]
    New,
    /// Being handled.
    InProgress,
    /// Paid.
    Paid,
    /// Shipped.
    Fulfilled,
    /// Canceled (terminal).
    Canceled,
    /// Refunded (terminal).
    Refunded,
}

impl Status {
    /// The stored value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::InProgress => "InProgress",
            Self::Paid => "Paid",
            Self::Fulfilled => "Fulfilled",
            Self::Canceled => "Canceled",
            Self::Refunded => "Refunded",
        }
    }

    /// The statuses an order may move to from this one.
    #[must_use]
    pub const fn allowed_transitions(self) -> &'static [Self] {
        match self {
            Self::New => &[Self::InProgress, Self::Canceled],
            Self::InProgress => &[Self::Paid, Self::Canceled],
            Self::Paid => &[Self::Fulfilled, Self::Refunded],
            Self::Fulfilled => &[Self::Refunded],
            Self::Canceled | Self::Refunded => &[],
        }
    }

    /// Whether an order may move from this status to `to`.
    #[must_use]
    pub fn can_transition_to(self, to: Self) -> bool {
        self.allowed_transitions().contains(&to)
    }

    /// Whether no status follows this one.
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        self.allowed_transitions().is_empty()
    }

    /// The order timestamp column stamped when an order enters this status.
    #[must_use]
    pub const fn timestamp_column(self) -> Option<&'static str> {
        match self {
            Self::New => None,
            Self::InProgress => Some("in_progress_at"),
            Self::Paid => Some("paid_at"),
            Self::Fulfilled => Some("fulfilled_at"),
            Self::Canceled => Some("canceled_at"),
            Self::Refunded => Some("refunded_at"),
        }
    }
}

impl std::fmt::Display for Status {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Whether catalog prices include tax (`gross`) or exclude it (`net`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
pub enum PriceType {
    /// Tax-exclusive: tax is added on top.
    Net,
    /// Tax-inclusive: tax is extracted from the price.
    #[default]
    Gross,
}

impl PriceType {
    /// The stored value (`net`, `gross`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Net => "net",
            Self::Gross => "gross",
        }
    }
}

impl std::fmt::Display for PriceType {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Why a variant's stock moved (stored as `Received`, `Sold`, …, as PHP's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Enum, Helpers)]
pub enum StockReason {
    /// A delivery came in.
    Received,
    /// Goods left with a fulfilled order.
    Sold,
    /// A placed order holds the goods.
    Reserved,
    /// A hold was freed.
    Released,
    /// A customer sent goods back.
    Returned,
    /// A correction (a count, shrinkage); either way.
    #[default]
    Manual,
}

impl StockReason {
    /// The stored value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Received => "Received",
            Self::Sold => "Sold",
            Self::Reserved => "Reserved",
            Self::Released => "Released",
            Self::Returned => "Returned",
            Self::Manual => "Manual",
        }
    }

    /// The sign a delta for this reason must carry: +1 adds (received, returned, reserved), -1
    /// removes (sold, released), 0 either way (manual). A zero delta is refused for every reason.
    #[must_use]
    pub const fn direction(self) -> i64 {
        match self {
            Self::Received | Self::Returned | Self::Reserved => 1,
            Self::Sold | Self::Released => -1,
            Self::Manual => 0,
        }
    }

    /// Whether this reason moves the reserved (held) quantity rather than the on-hand stock.
    #[must_use]
    pub const fn affects_reserved(self) -> bool {
        matches!(self, Self::Reserved | Self::Released)
    }
}

impl std::fmt::Display for StockReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_follow_the_php_machine() {
        assert!(Status::New.can_transition_to(Status::InProgress));
        assert!(!Status::New.can_transition_to(Status::Paid));
        assert!(Status::Refunded.is_terminal());
        assert!(!Status::Paid.is_terminal());
        assert_eq!(Status::New.timestamp_column(), None);
        assert_eq!(Status::Refunded.timestamp_column(), Some("refunded_at"));
        assert_eq!(Status::InProgress.to_string(), "InProgress");
        assert_eq!(PriceType::Net.to_string(), "net");
        assert_eq!(StockReason::Released.direction(), -1);
        assert_eq!(StockReason::Manual.direction(), 0);
        assert!(StockReason::Reserved.affects_reserved());
        assert_eq!(StockReason::Returned.to_string(), "Returned");
    }
}
