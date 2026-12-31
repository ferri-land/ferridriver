//! What a page says about itself, out of sight of who reads it.

use serde::{Deserialize, Serialize};

use super::read::Named;

/// What a page says about itself.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Metadata {
  /// `<link rel="canonical">`, in full.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub canonical_url: Option<String>,
  /// The language the document is marked with.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub lang: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub description: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub site_name: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub author: Option<String>,
  /// When it was published, as the page writes it.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub published: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub modified: Option<String>,
  /// The `og:*` properties.
  #[serde(skip_serializing_if = "Named::is_empty")]
  pub open_graph: Named,
  /// The other `<meta>` of the page, by name, the first of each.
  #[serde(skip_serializing_if = "Named::is_empty")]
  pub meta: Named,
  /// Its JSON-LD, one value for each thing described. A script that is not JSON is left
  /// out.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub json_ld: Vec<serde_json::Value>,
  /// Its microdata: `type`, `id` and `properties` of each item.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub microdata: Vec<serde_json::Value>,
  /// Its RSS, Atom and JSON feeds.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub feeds: Vec<LinkedDocument>,
  /// The same page in other languages and formats.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub alternates: Vec<LinkedDocument>,
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub icons: Vec<LinkedDocument>,
}

/// A `<link>` of the page to another document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LinkedDocument {
  /// Where it is, in full.
  pub url: String,
  /// Its media type.
  #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
  pub kind: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub title: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub language: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub sizes: Option<String>,
}

/// The same as the page's script tells it.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Raw {
  title: String,
  language: Option<String>,
  published: Option<String>,
  meta: Vec<(String, String)>,
  links: Vec<RawLink>,
  json_ld: Vec<String>,
  microdata: Vec<serde_json::Value>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawLink {
  rel: String,
  #[serde(flatten)]
  document: LinkedDocument,
}

impl Raw {
  /// The title, and the rest.
  pub(super) fn into_metadata(self) -> (String, Metadata) {
    let mut metadata = Metadata {
      lang: self.language,
      microdata: self.microdata,
      ..Metadata::default()
    };
    for (name, content) in self.meta {
      let named = if name.to_ascii_lowercase().starts_with("og:") {
        &mut metadata.open_graph
      } else {
        &mut metadata.meta
      };
      named.entry(name).or_insert(content);
    }
    for block in self.json_ld {
      match serde_json::from_str(&block) {
        Ok(serde_json::Value::Array(items)) => metadata.json_ld.extend(items),
        Ok(item) => metadata.json_ld.push(item),
        Err(error) => tracing::debug!(%error, "JSON-LD that is not JSON"),
      }
    }
    for RawLink { rel, document } in self.links {
      let rels: Vec<&str> = rel.split_ascii_whitespace().collect();
      if rels.contains(&"canonical") {
        metadata.canonical_url.get_or_insert(document.url);
      } else if rels.contains(&"alternate") {
        let feed = document.kind.as_deref().is_some_and(|kind| {
          ["rss", "atom", "feed+json", "rdf"]
            .iter()
            .any(|feed| kind.contains(feed))
        });
        if feed {
          &mut metadata.feeds
        } else {
          &mut metadata.alternates
        }
        .push(document);
      } else if rel.contains("icon") {
        metadata.icons.push(document);
      }
    }
    let first = |names: &[&str]| {
      names
        .iter()
        .find_map(|name| metadata.meta.get(*name).or_else(|| metadata.open_graph.get(*name)))
        .cloned()
    };
    let described = |name: &str| {
      let value = metadata.json_ld.iter().find_map(|item| item.get(name))?;
      let value = value.get(0).unwrap_or(value);
      value
        .as_str()
        .or_else(|| value.get("name")?.as_str())
        .map(str::to_owned)
    };
    let description =
      first(&["description", "og:description", "twitter:description"]).or_else(|| described("description"));
    let author = first(&["author", "article:author", "twitter:creator"]).or_else(|| described("author"));
    let published = first(&["article:published_time", "datePublished", "date"])
      .or_else(|| described("datePublished"))
      .or(self.published);
    let modified =
      first(&["article:modified_time", "og:updated_time", "dateModified"]).or_else(|| described("dateModified"));
    let site_name = first(&["og:site_name", "application-name"]);
    let metadata = Metadata {
      description,
      site_name,
      author,
      published,
      modified,
      ..metadata
    };
    (self.title, metadata)
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  #[test]
  fn what_a_page_says_about_itself_is_sorted_out() -> serde_json::Result<()> {
    let raw: Raw = serde_json::from_value(json!({
      "title": "Acme Pro Widget",
      "language": "en",
      "meta": [["og:title", "Widget"], ["og:title", "Later"], ["description", "Fast"], ["twitter:card", "summary"]],
      "links": [
        { "rel": "canonical", "url": "https://shop.example.com/p" },
        { "rel": "alternate", "url": "https://shop.example.com/feed", "type": "application/rss+xml", "title": "News" },
        { "rel": "alternate", "url": "https://shop.example.com/de", "language": "de" },
        { "rel": "shortcut icon", "url": "https://shop.example.com/i.png", "sizes": "32x32" }
      ],
      "jsonLd": [
        r#"{"@type":"Product","name":"Widget","author":[{"@type":"Person","name":"Acme"}],"datePublished":"2026-01-02"}"#,
        r#"[{"@type":"BreadcrumbList"}]"#,
        "not json{{"
      ]
    }))?;
    let (title, metadata) = raw.into_metadata();
    assert_eq!(title, "Acme Pro Widget");
    assert_eq!(metadata.canonical_url.as_deref(), Some("https://shop.example.com/p"));
    assert_eq!(metadata.open_graph.get("og:title").map(String::as_str), Some("Widget"));
    assert_eq!(metadata.description.as_deref(), Some("Fast"));
    assert_eq!(metadata.author.as_deref(), Some("Acme"));
    assert_eq!(metadata.published.as_deref(), Some("2026-01-02"));
    assert_eq!(metadata.json_ld.len(), 2);
    assert_eq!(metadata.feeds[0].title.as_deref(), Some("News"));
    assert_eq!(metadata.alternates[0].language.as_deref(), Some("de"));
    assert_eq!(metadata.icons[0].sizes.as_deref(), Some("32x32"));
    Ok(())
  }
}
