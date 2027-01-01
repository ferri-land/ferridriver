//! What the browsers that ferridriver drives can do, and how they differ on the wire.
//!
//! [`Feature`] names what a caller can ask for. What a protocol and a browser do not have is in
//! [`lacks`], each with the reason and with what to do instead, and nowhere else. A
//! [`Deviation`] is a habit of a browser that its backend makes up for.

mod deviation;
mod feature;
pub mod lacks;
mod support;

pub use deviation::{Deviation, Deviations, known};
pub use feature::{Feature, Features, UnknownFeature};
pub use support::{Lack, Refused, Support, Text, always, no, no_but};
