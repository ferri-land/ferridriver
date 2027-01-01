//! What ferridriver knows of the browsers it drives.
//!
//! A [`Product`] is a browser, and its [`Description`] is all that is said of it: its names, its
//! channels, where it is found and published, how one that runs is recognised. Those that
//! ferridriver ships are in [`products`], and nothing else names them.
//!
//! [`Feature`] names what a caller can ask for. What a protocol and a browser do not have is in
//! [`lacks`], each with the reason and with what to do instead, and nowhere else. A
//! [`Deviation`] is a habit of a browser that its backend makes up for.

mod condition;
mod description;
mod deviation;
mod feature;
pub mod lacks;
mod product;
pub mod products;
mod protocol;
mod release;
mod support;

pub use condition::Condition;
pub use description::{Channel, Description, Family, Find, Place, Profile, Tell, VersionFrom};
pub use deviation::{Deviation, Deviations, met};
pub use feature::{Feature, Features, UnknownFeature};
pub use product::{Product, UnknownBrowser};
pub use protocol::{Protocol, UnknownProtocol};
pub use release::{Build, Newest, Release, Source, build, version_after};
pub use support::{Lack, Refused, Support, always, no, no_but};

use std::borrow::Cow;

/// Compiled in, or read from a configuration.
pub type Text = Cow<'static, str>;

/// As [`Text`], of anything.
pub type List<T> = Cow<'static, [T]>;
