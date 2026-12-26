//! Re-export of [`ferridriver_expect`]'s value matchers in the test
//! runner's `expect` namespace.

pub use ferridriver_expect::{
  ASYM_TAG_KEY, Asymmetric, ExpectFn, ExpectValue, ThrowMatcher, ThrownError, TypeTag, deep_equal, expect_fn,
  expect_value, match_object,
};
