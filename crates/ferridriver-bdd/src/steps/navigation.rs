//! Where the scenario is, and going somewhere else.

use ferridriver::options::StringOrRegex;
use ferridriver_bdd_macros::{given, step, then, when};
use ferridriver_test::expect::expect;

use crate::step::StepError;
use crate::world::BrowserWorld;

async fn open(world: &BrowserWorld, url: &str) -> Result<(), StepError> {
  let goto = world.page()?.goto(super::resolve_url(url)).await;
  goto
    .map(|_| ())
    .map_err(|e| StepError::wrap(format!("open \"{url}\""), &e))
}

#[given("I am on {string}")]
async fn am_on(world: &mut BrowserWorld, url: String) {
  open(world, &url).await?;
}

#[when("I go to {string}")]
async fn go_to(world: &mut BrowserWorld, url: String) {
  open(world, &url).await?;
}

#[when("I go back")]
async fn go_back(world: &mut BrowserWorld) {
  let back = world.page()?.go_back().await;
  back.map_err(|e| StepError::wrap("go back", &e))?;
}

#[when("I go forward")]
async fn go_forward(world: &mut BrowserWorld) {
  let forward = world.page()?.go_forward().await;
  forward.map_err(|e| StepError::wrap("go forward", &e))?;
}

#[step("I reload the page")]
async fn reload(world: &mut BrowserWorld) {
  let reload = world.page()?.reload().await;
  reload.map_err(|e| StepError::wrap("reload the page", &e))?;
}

/// The addresses `url` stands for. `*` is any part of one, and a query or a
/// fragment only has to be right when it is given.
fn address(url: &str) -> StringOrRegex {
  let whole = super::resolve_url(url);
  let mut pattern = String::from("^");
  // Without a server of the run's own, a path is on whichever site it is.
  if whole.starts_with('/') {
    pattern += "[a-z]+://[^/]*";
  }
  let plain = !whole.contains(['?', '#']);
  let written = if plain { whole.trim_end_matches('/') } else { &whole };
  pattern += &regex::escape(written).replace(r"\*", ".*");
  if plain {
    pattern += "/?";
  }
  if !whole.contains('?') {
    pattern += r"(?:\?[^#]*)?";
  }
  if !whole.contains('#') {
    pattern += "(?:#.*)?";
  }
  pattern.push('$');
  StringOrRegex::regex(pattern, "")
}

#[then("I should be on {string}")]
async fn should_be_on(world: &mut BrowserWorld, url: String) {
  expect(world.page()?).to_have_url(address(&url)).await?;
}

#[then("I should not be on {string}")]
async fn should_not_be_on(world: &mut BrowserWorld, url: String) {
  expect(world.page()?).not().to_have_url(address(&url)).await?;
}

#[then("the page title should be {string}")]
async fn title_should_be(world: &mut BrowserWorld, title: String) {
  expect(world.page()?).to_have_title(title.as_str()).await?;
}

#[then("the page title should contain {string}")]
async fn title_should_contain(world: &mut BrowserWorld, part: String) {
  expect(world.page()?).to_contain_title(&part).await?;
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn an_address_leaves_out_what_it_does_not_say() {
    let on = |url: &str, at: &str| {
      let StringOrRegex::Regex { source, .. } = address(url) else {
        panic!("{url} is a regular expression");
      };
      regex::Regex::new(&source).expect("a regular expression").is_match(at)
    };
    assert!(on("/cart", "https://shop.example.com/cart"));
    assert!(on("/cart", "https://shop.example.com/cart?coupon=1#top"));
    assert!(!on("/cart", "https://shop.example.com/cart/pay"));
    assert!(on("/orders/*", "https://shop.example.com/orders/12?new"));
    assert!(on("/find?q=tea", "https://shop.example.com/find?q=tea"));
    assert!(!on("/find?q=tea", "https://shop.example.com/find?q=coffee"));
    assert!(on("https://example.com", "https://example.com/"));
    assert!(on("/", "https://shop.example.com/"));
    assert!(!on("/", "https://shop.example.com/cart"));
  }
}
