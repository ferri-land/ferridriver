//! Which files a mock may read under the permissions of the realm.

use std::path::{Path, PathBuf};

use ferrijs::js::Ctx;

use crate::bindings::convert::{readable, writable};

/// Validate all inline YAML/JSON and filesystem inputs passed to `routeMock`
/// when the realm has restricted filesystem read permissions.
pub(super) fn validate_route_mock_inputs(
  ctx: &Ctx<'_>,
  yaml: Option<&str>,
  json: Option<&str>,
  dir: Option<&Path>,
  path: Option<&Path>,
  file: Option<&Path>,
  files: &[PathBuf],
) -> ferrijs::js::Result<()> {
  if let Some(yaml_str) = yaml
    && let Ok(collection) = ferrimock::config::MockCollectionConfig::from_yaml(yaml_str)
  {
    validate_collection_paths(ctx, &collection, None)?;
  }
  if let Some(json_str) = json
    && let Ok(collection) = ferrimock::config::MockCollectionConfig::from_json(json_str)
  {
    validate_collection_paths(ctx, &collection, None)?;
  }
  for candidate in [dir, path, file].into_iter().flatten() {
    validate_mock_path_tree(ctx, candidate)?;
  }
  for entry in files {
    validate_mock_path_tree(ctx, entry)?;
  }
  Ok(())
}

/// Whether this realm has restricted filesystem read permissions.
pub(super) fn is_read_restricted(ctx: &Ctx<'_>) -> bool {
  let Some(container) = ferrijs::access::container(ctx) else {
    return false;
  };
  let perms = container.permissions();
  !(perms.read.is_all() && perms.deny.read.is_empty())
}

/// Whether this realm runs under any sandbox restriction on filesystem,
/// network, or process execution (disabling automatic `.js`/`.ts` mock script
/// loading inside directories).
pub(super) fn is_sandboxed(ctx: &Ctx<'_>) -> bool {
  let Some(container) = ferrijs::access::container(ctx) else {
    return false;
  };
  let perms = container.permissions();
  !(perms.read.is_all()
    && perms.deny.read.is_empty()
    && perms.write.is_all()
    && perms.deny.write.is_empty()
    && perms.net.is_all()
    && perms.deny.net.is_empty()
    && perms.run.is_all()
    && perms.deny.run.is_empty())
}

fn resolve_collection_ref(base_dir: Option<&Path>, raw: &str) -> PathBuf {
  let p = Path::new(raw);
  if p.is_absolute() {
    p.to_path_buf()
  } else if let Some(dir) = base_dir {
    dir.join(p)
  } else {
    p.to_path_buf()
  }
}

fn check_response_paths(
  ctx: &Ctx<'_>,
  base_dir: Option<&Path>,
  resp: &ferrimock::config::ResponseConfig,
) -> ferrijs::js::Result<()> {
  match &resp.body {
    ferrimock::config::Body::File(file) if !file.starts_with("data:") => {
      readable_whole(ctx, &resolve_collection_ref(base_dir, file))
    },
    ferrimock::config::Body::TemplateFile(file) => readable(ctx, &resolve_collection_ref(base_dir, file)),
    _ => Ok(()),
  }
}

/// [`readable`] for what may be a folder, which a mock serves all of: a grant for
/// it may leave out some of what is in it. Links are not followed, since none is
/// served that leads out of the folder.
fn readable_whole(ctx: &Ctx<'_>, path: &Path) -> ferrijs::js::Result<()> {
  readable(ctx, path)?;
  let Ok(entries) = std::fs::read_dir(path) else {
    return Ok(());
  };
  for entry in entries.flatten() {
    if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
      readable_whole(ctx, &entry.path())?;
    } else {
      readable(ctx, &entry.path())?;
    }
  }
  Ok(())
}

/// Validate every filesystem path referenced inside a parsed `ferrimock`
/// collection (`file` and `template: { file }` of `response`, `responses` and
/// `refused`, `serve`'s `schema`, `world.schemas`, `world.records`, `world.persistence`)
/// against the realm's permissions before `ferrimock` loads any of them.
fn validate_collection_paths(
  ctx: &Ctx<'_>,
  collection: &ferrimock::config::MockCollectionConfig,
  base_dir: Option<&Path>,
) -> ferrijs::js::Result<()> {
  for mock in &collection.mocks {
    if let Some(ref resp) = mock.response_config {
      check_response_paths(ctx, base_dir, resp)?;
    }
    for resp in mock.responses.iter().flat_map(|responses| responses.values()) {
      check_response_paths(ctx, base_dir, resp)?;
    }
    if let Some(ref refused) = mock.refused {
      check_response_paths(ctx, base_dir, refused)?;
    }
    if let Some(ref serve) = mock.serve
      && let Some(schema) = &serve.schema
    {
      let resolved = resolve_collection_ref(base_dir, schema);
      readable(ctx, &resolved)?;
    }
  }
  if let Some(ref world) = collection.world {
    for schema in &world.schemas {
      let resolved = resolve_collection_ref(base_dir, schema);
      readable(ctx, &resolved)?;
    }
    // Either the records themselves or the name of the file that has them.
    let records = serde_json::to_value(&world.records).unwrap_or_default();
    if let Some(records) = records.as_str() {
      readable(ctx, &resolve_collection_ref(base_dir, records))?;
    }
    if let Some(ref persistence) = world.persistence {
      let resolved = resolve_collection_ref(base_dir, persistence);
      readable(ctx, &resolved)?;
      writable(ctx, &resolved)?;
    }
  }
  Ok(())
}

fn validate_collection_file_refs(ctx: &Ctx<'_>, file_path: &Path) -> ferrijs::js::Result<()> {
  let Some(ext) = file_path.extension().and_then(|e| e.to_str()) else {
    return Ok(());
  };
  let lower = ext.to_ascii_lowercase();
  let Ok(content) = std::fs::read_to_string(file_path) else {
    return Ok(());
  };
  let parsed = match lower.as_str() {
    "yaml" | "yml" => ferrimock::config::MockCollectionConfig::from_yaml(&content).ok(),
    "json" => ferrimock::config::MockCollectionConfig::from_json(&content).ok(),
    _ => None,
  };
  if let Some(collection) = parsed {
    validate_collection_paths(ctx, &collection, file_path.parent())?;
  }
  Ok(())
}

/// Validate a file or directory passed to `routeMock` under a read-restricted
/// realm: verifies canonical targets, rejects symlinks inside loaded
/// directories whose target fails `readable(ctx, ...)`, and checks internal
/// `file:` references inside YAML/JSON mock files.
fn validate_mock_path_tree(ctx: &Ctx<'_>, root: &Path) -> ferrijs::js::Result<()> {
  readable(ctx, root)?;
  if let Ok(canonical) = std::fs::canonicalize(root) {
    readable(ctx, &canonical)?;
  }
  let Ok(meta) = std::fs::metadata(root) else {
    return Ok(());
  };
  if meta.is_file() {
    return validate_collection_file_refs(ctx, root);
  }
  if !meta.is_dir() {
    return Ok(());
  }
  let Ok(entries) = std::fs::read_dir(root) else {
    return Ok(());
  };
  for entry in entries.flatten() {
    let entry_path = entry.path();
    readable(ctx, &entry_path)?;
    if let Ok(sym_meta) = std::fs::symlink_metadata(&entry_path)
      && sym_meta.file_type().is_symlink()
    {
      if let Ok(canonical) = std::fs::canonicalize(&entry_path) {
        readable(ctx, &canonical)?;
      } else if let Ok(target) = std::fs::read_link(&entry_path) {
        let resolved = if target.is_absolute() {
          target
        } else {
          entry_path
            .parent()
            .map_or_else(|| target.clone(), |parent| parent.join(&target))
        };
        readable(ctx, &resolved)?;
      }
    }
    if entry_path.is_file() {
      validate_collection_file_refs(ctx, &entry_path)?;
    }
  }
  Ok(())
}
