//! What the browsers that ferridriver drives can do.
//!
//! [`Feature`] names what a caller can ask for. What a protocol and a browser do not have is in
//! [`lacks`], each with the reason and with what to do instead, and nowhere else.

mod feature;
pub mod lacks;
mod support;

pub use feature::{Feature, Features, UnknownFeature};
pub use support::{Lack, Refused, Support, Text, always, no, no_but};
