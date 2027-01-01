use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "platform", rename_all = "camelCase")]
pub enum DeviceTarget {
  Android(crate::android::AndroidOptions),
  Ios(crate::ios::IosOptions),
}

impl DeviceTarget {
  #[must_use]
  pub fn browser(&self) -> crate::Product {
    match self {
      Self::Android(_) => crate::backend::Protocol::Cdp.usual_product(),
      Self::Ios(_) => crate::products::SAFARI,
    }
  }

  /// What the browser lacks there beside what it lacks anywhere.
  #[must_use]
  pub fn lacks(&self) -> &'static [crate::Lack] {
    match self {
      Self::Android(_) => ferridriver_product::lacks::CHROME_ON_A_DEVICE,
      Self::Ios(_) => ferridriver_product::lacks::SAFARI_ON_A_DEVICE,
    }
  }

  #[must_use]
  pub fn backend(&self) -> crate::backend::BackendKind {
    match self {
      Self::Android(_) => crate::backend::BackendKind::CdpWs,
      Self::Ios(_) => crate::backend::BackendKind::WebDriver,
    }
  }
}
