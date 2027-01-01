//! The browsers that ferridriver ships with, one file for each.

use crate::Product;

mod blood_browser;
pub mod chromium;
mod firefox;
mod ladybird;
mod lightpanda;
mod safari;
mod webkit;

pub const CHROMIUM: Product = Product(&chromium::DESCRIPTION);
pub const FIREFOX: Product = Product(&firefox::DESCRIPTION);
pub const WEBKIT: Product = Product(&webkit::DESCRIPTION);
pub const SAFARI: Product = Product(&safari::DESCRIPTION);
pub const LADYBIRD: Product = Product(&ladybird::DESCRIPTION);
pub const LIGHTPANDA: Product = Product(&lightpanda::DESCRIPTION);
pub const BLOOD_BROWSER: Product = Product(&blood_browser::DESCRIPTION);

pub(crate) const ALL: [Product; 7] = [CHROMIUM, FIREFOX, WEBKIT, SAFARI, LADYBIRD, LIGHTPANDA, BLOOD_BROWSER];
