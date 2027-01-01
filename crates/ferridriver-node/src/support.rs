//! What a browser can do, as JavaScript sees it.

use napi_derive::napi;

/// Whether a browser can do something, and if not why, and what to do instead.
#[napi(object)]
pub struct BrowserSupport {
  #[napi(ts_type = "'yes' | 'unverified' | 'no'")]
  pub state: String,
  pub why: Option<String>,
  pub instead: Option<String>,
}

impl From<ferridriver::Support> for BrowserSupport {
  fn from(support: ferridriver::Support) -> Self {
    let (state, why, instead) = match support {
      ferridriver::Support::Yes => ("yes", None, None),
      ferridriver::Support::Unverified => ("unverified", None, None),
      ferridriver::Support::No { why, instead } => ("no", Some(why), instead),
    };
    Self {
      state: state.to_owned(),
      why: why.map(Into::into),
      instead: instead.map(Into::into),
    }
  }
}

pub(crate) fn feature(name: String) -> napi::Result<ferridriver::Feature> {
  ferridriver::Feature::try_from(name)
    .map_err(|unknown| napi::Error::new(napi::Status::InvalidArg, unknown.to_string()))
}
