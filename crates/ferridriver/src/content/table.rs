//! The rows and columns of a table, with cells that span several repeated or left empty.

use serde::{Deserialize, Serialize};

use super::tree::{Attr, Tag, Tree};

/// What a page can claim a cell spans.
const MAX_SPAN: usize = 100;
/// How many places a table may have for each cell written in it, beyond a first few.
const MAX_SPARSE: usize = 20;
const FEW_PLACES: usize = 1_000;

/// A table's cells by position. A cell over several rows is in each of them; one over
/// several columns is in the first, and the others are empty.
pub(super) struct Grid {
  pub caption: Option<usize>,
  pub rows: Vec<Vec<Option<usize>>>,
  /// How many of the rows are the header: one or none.
  pub header_rows: usize,
  pub columns: usize,
}

/// A table's rows in the order they show: the head, the body, the foot.
struct Written {
  caption: Option<usize>,
  rows: Vec<usize>,
  headed: bool,
}

impl Written {
  fn of(tree: &Tree<'_>, at: usize, skipped: &impl Fn(usize) -> bool) -> Self {
    let mut caption = None;
    let (mut head, mut body, mut foot) = (Vec::new(), Vec::new(), Vec::new());
    for child in tree.children(at).filter(|&child| !skipped(child)) {
      let rows = tree
        .children(child)
        .filter(|&row| tree.tag(row) == Some(Tag::Tr) && !skipped(row));
      match tree.tag(child) {
        Some(Tag::Caption) => caption = Some(child),
        Some(Tag::Thead) => head.extend(rows),
        Some(Tag::Tfoot) => foot.extend(rows),
        Some(Tag::Tr) => body.push(child),
        _ => body.extend(rows),
      }
    }
    let headed = !head.is_empty();
    head.extend(body);
    head.extend(foot);
    Self {
      caption,
      rows: head,
      headed,
    }
  }
}

impl Grid {
  /// The grid of the table at `at`, or `None` for one that only arranges a page.
  pub(super) fn of(tree: &Tree<'_>, at: usize, skip: Option<&[bool]>) -> Option<Self> {
    if tree.attribute(at, Attr::Role).is_some() {
      return None;
    }
    let skipped = |at: usize| skip.is_some_and(|skip| skip.get(at) == Some(&true));
    let holds_layout = tree.descendants(at).any(|at| {
      matches!(tree.tag(at), Some(tag) if tag == Tag::Table || tag == Tag::Pre || tag.heading_level().is_some())
        && !skipped(at)
    });
    if holds_layout {
      return None;
    }
    let Written {
      caption,
      rows: written,
      headed,
    } = Written::of(tree, at, &skipped);

    let mut rows: Vec<Vec<Option<usize>>> = Vec::with_capacity(written.len());
    // Cells that reach into the rows below: how many more, by column.
    let mut hanging: Vec<Option<(usize, usize)>> = Vec::new();
    let (mut cells, mut places) = (0, 0);
    let mut first_row_heads = true;
    let mut any_header = false;
    for &row in &written {
      let mut line: Vec<Option<usize>> = Vec::new();
      let hang = |line: &mut Vec<Option<usize>>, hanging: &mut Vec<Option<(usize, usize)>>| {
        while let Some(Some((left, cell))) = hanging.get_mut(line.len()) {
          line.push((*cell != usize::MAX).then_some(*cell));
          *left -= 1;
          if *left == 0 {
            hanging[line.len() - 1] = None;
          }
        }
      };
      for cell in tree.children(row) {
        let Some(tag @ (Tag::Td | Tag::Th)) = tree.tag(cell) else {
          continue;
        };
        any_header |= tag == Tag::Th;
        if rows.is_empty() {
          first_row_heads &= tag == Tag::Th;
        }
        hang(&mut line, &mut hanging);
        let span = |name| {
          let told = tree.number(cell, name).unwrap_or(1);
          usize::try_from(told).unwrap_or(1).clamp(1, MAX_SPAN)
        };
        let (across, down) = (span(Attr::Columns), span(Attr::Rows));
        for column in 0..across {
          if down > 1 {
            if hanging.len() <= line.len() {
              hanging.resize(line.len() + 1, None);
            }
            // The columns a cell spans beyond its first are empty in every row.
            hanging[line.len()] = Some((down - 1, if column == 0 { cell } else { usize::MAX }));
          }
          line.push((column == 0 && !skipped(cell)).then_some(cell));
        }
        cells += 1;
      }
      hang(&mut line, &mut hanging);
      places += line.len();
      if places > FEW_PLACES + cells * MAX_SPARSE {
        return None;
      }
      if !line.is_empty() {
        rows.push(line);
      }
    }
    let says = |cell: &Option<usize>| cell.is_some_and(|cell| tree.end(cell) > cell + 1);
    let columns = rows
      .iter()
      .filter_map(|row| row.iter().rposition(says))
      .max()
      .map_or(0, |last| last + 1);
    let header_rows = usize::from(headed || (first_row_heads && rows.len() > 1));
    // Data fills its places. What only arranges a page leaves many empty, and names none.
    let filled: usize = rows
      .iter()
      .map(|row| row.iter().filter(|cell| says(cell)).count())
      .sum();
    let sparse = filled * 10 < rows.len() * columns * 6;
    let arranges = !any_header && caption.is_none() && (columns < 2 || rows.len() < 2 || sparse);
    if columns == 0 || arranges {
      return None;
    }
    for row in &mut rows {
      row.resize(columns, None);
    }
    Some(Self {
      caption,
      rows,
      header_rows,
      columns,
    })
  }
}

/// A table of a page, its cells as text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedTable {
  /// What its `<caption>` says.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub caption: Option<String>,
  /// The header row, empty when the table has none.
  #[serde(default)]
  pub headers: Vec<String>,
  /// The other rows. A cell that spans rows is repeated in each; one that spans columns
  /// leaves the others it covers empty.
  #[serde(default)]
  pub rows: Vec<Vec<String>>,
  /// Rows were left out because there were more than asked for.
  #[serde(default)]
  pub truncated: bool,
}

impl ExtractedTable {
  /// The table as comma-separated values, in the way of RFC 4180. A cell that a
  /// spreadsheet would run as a formula is kept as it is: it is data here.
  #[must_use]
  pub fn to_csv(&self) -> String {
    let mut out = String::new();
    let headers = (!self.headers.is_empty()).then_some(&self.headers);
    for row in headers.into_iter().chain(&self.rows) {
      for (at, cell) in row.iter().enumerate() {
        if at > 0 {
          out.push(',');
        }
        if cell.contains([',', '"', '\n', '\r']) {
          out.push('"');
          out.push_str(&cell.replace('"', "\"\""));
          out.push('"');
        } else {
          out.push_str(cell);
        }
      }
      out.push_str("\r\n");
    }
    out
  }
}
