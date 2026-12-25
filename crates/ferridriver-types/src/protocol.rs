//! What the crates of the browser protocols have in common: a command that
//! names its method and its answer, whatever protocol it is of.

use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;

/// A command, with its method and its answer.
pub trait Command: Serialize {
  const METHOD: &'static str;
  type Response: DeserializeOwned;
}

/// What a browser and its pages tell of by themselves, in one protocol.
pub trait Event: Sized {
  /// The event a notification is. `None` for one this protocol does not
  /// have.
  ///
  /// # Errors
  /// When it does not say what the protocol has it say.
  fn parse(method: &str, params: &[u8]) -> Result<Option<Self>, serde_json::Error>;
}

/// The answer of a command that has nothing to say: `{}`, `null`, or
/// something nobody asked for.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct EmptyResponse;

impl<'de> Deserialize<'de> for EmptyResponse {
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    IgnoredAny::deserialize(deserializer).map(|_| Self)
  }
}

/// Reads a value that is there, `null` included: what is left out stands for
/// `undefined`.
///
/// # Errors
/// When what is there is not JSON.
pub fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<serde_json::Value>, D::Error> {
  Deserialize::deserialize(deserializer).map(Some)
}

/// Reads a value a browser may have none of: `null` is its default, as is
/// what is left out.
///
/// # Errors
/// When what is there is something else.
pub fn or_default<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(deserializer: D) -> Result<T, D::Error> {
  Option::deserialize(deserializer).map(Option::unwrap_or_default)
}

/// The headers of a message, which the protocols have as an object, in the order they came.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Headers(pub Vec<(String, String)>);

impl<N: Into<String>, V: Into<String>> FromIterator<(N, V)> for Headers {
  fn from_iter<I: IntoIterator<Item = (N, V)>>(headers: I) -> Self {
    let headers = headers.into_iter();
    Self(headers.map(|(name, value)| (name.into(), value.into())).collect())
  }
}

impl Serialize for Headers {
  fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_map(self.0.iter().map(|(name, value)| (name, value)))
  }
}

impl<'de> Deserialize<'de> for Headers {
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    struct Read;
    impl<'de> serde::de::Visitor<'de> for Read {
      type Value = Headers;

      fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("headers by name")
      }

      fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Headers, A::Error> {
        let mut headers = Vec::with_capacity(map.size_hint().unwrap_or(0));
        while let Some(header) = map.next_entry()? {
          headers.push(header);
        }
        Ok(Headers(headers))
      }
    }
    deserializer.deserialize_map(Read)
  }
}

/// The name the protocol has for `value`, one of its enums.
#[must_use]
pub fn name_of<T: Serialize>(value: T) -> String {
  match serde_json::to_value(value) {
    Ok(serde_json::Value::String(name)) => name,
    _ => String::new(),
  }
}

/// A command already in words: one of a list of different ones, or one sent
/// often enough to write only once.
#[derive(Debug)]
pub struct Prepared {
  method: &'static str,
  params: Result<Box<RawValue>, serde_json::Error>,
}

impl Prepared {
  #[must_use]
  pub fn new<C: Command>(command: &C) -> Self {
    Self {
      method: C::METHOD,
      params: serde_json::value::to_raw_value(command),
    }
  }

  #[must_use]
  pub fn method(&self) -> &'static str {
    self.method
  }

  /// What the command says.
  ///
  /// # Errors
  /// When it could not be written as JSON.
  pub fn params(&self) -> Result<&RawValue, &serde_json::Error> {
    self.params.as_deref()
  }

  /// The method, and what the command says.
  ///
  /// # Errors
  /// When it could not be written as JSON.
  pub fn into_parts(self) -> Result<(&'static str, Box<RawValue>), serde_json::Error> {
    Ok((self.method, self.params?))
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn headers_keep_the_order_they_came_in() {
    let told = r#"{"x-z":"1","x-a":"2","x-m":"3"}"#;
    let headers: Headers = serde_json::from_str(told).unwrap();
    assert_eq!(headers, Headers::from_iter([("x-z", "1"), ("x-a", "2"), ("x-m", "3")]));
    assert_eq!(serde_json::to_string(&headers).unwrap(), told);
  }

  #[derive(Serialize)]
  struct Greet<'a> {
    name: &'a str,
  }

  impl Command for Greet<'_> {
    const METHOD: &'static str = "Page.greet";
    type Response = EmptyResponse;
  }

  #[test]
  fn an_empty_answer_may_be_anything() {
    for answer in ["{}", "null", r#"{"ignored":true}"#] {
      assert_eq!(serde_json::from_str::<EmptyResponse>(answer).unwrap(), EmptyResponse);
    }
  }

  #[test]
  fn a_prepared_command_keeps_its_method_and_words() {
    let prepared = Prepared::new(&Greet { name: "sashoush" });
    assert_eq!(prepared.method(), "Page.greet");
    assert_eq!(prepared.params().unwrap().get(), r#"{"name":"sashoush"}"#);
  }
}
