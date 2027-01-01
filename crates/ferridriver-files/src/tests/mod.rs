//! What is read from a file, and that its parts are the whole.

use std::path::PathBuf;

use crate::{Kind, ReadError, ReadOptions, read};

mod pdf;

fn file(name: &str, bytes: impl AsRef<[u8]>) -> (tempfile::TempDir, PathBuf) {
  let dir = tempfile::tempdir().unwrap();
  let path = dir.path().join(name);
  std::fs::write(&path, bytes).unwrap();
  (dir, path)
}

fn text(name: &str, bytes: impl AsRef<[u8]>) -> String {
  let (_dir, path) = file(name, bytes);
  read(&path, &ReadOptions::default()).unwrap().text
}

#[test]
fn rows_come_as_json_whatever_separates_them() {
  let rows = "[\"Name\",\"Preis\"]\n[\"Stuhl; rot\",\"1.284,50\"]\n[\"zwei\\nZeilen\",\"\"]\n";
  assert_eq!(
    text("a.csv", "Name;Preis\r\n\"Stuhl; rot\";1.284,50\r\n\"zwei\nZeilen\";\n"),
    rows
  );
  assert_eq!(
    text("a.tsv", "Name\tPreis\nStuhl; rot\t1.284,50\n\"zwei\nZeilen\"\t\n"),
    rows
  );
  assert_eq!(text("a.csv", "one\ntwo, three\n"), "[\"one\"]\n[\"two\",\" three\"]\n");
}

#[test]
fn a_row_far_down_comes_with_the_names_of_the_columns() {
  let (_dir, path) = file("a.csv", "n,square\n1,1\n2,4\n3,9\n");
  let options = ReadOptions {
    from: Some(4),
    ..ReadOptions::default()
  };
  assert_eq!(
    read(&path, &options).unwrap().text,
    "[\"n\",\"square\"]\n[\"3\",\"9\"]\n"
  );
  let beyond = ReadOptions {
    from: Some(9),
    ..ReadOptions::default()
  };
  let error = read(&path, &beyond).unwrap_err();
  assert!(matches!(error, ReadError::OutOfRange(_)), "{error}");
}

#[test]
fn text_is_read_in_the_encoding_it_is_in() {
  assert_eq!(text("a.txt", "\u{feff}Säule"), "Säule");
  assert_eq!(text("a.txt", b"S\xe4ule \x80"), "Säule €");
  let utf16: Vec<u8> = "\u{feff}Säule".encode_utf16().flat_map(u16::to_le_bytes).collect();
  assert_eq!(text("a.txt", utf16), "Säule");
  // A character across the edge of what is read at once.
  for before in 65_530..65_540 {
    let long = format!("{}äöü€", "x".repeat(before));
    assert!(text_from(&long, before).ends_with("äöü€"), "{before}");
  }
}

fn text_from(content: &str, offset: usize) -> String {
  let (_dir, path) = file("a.txt", content);
  let options = ReadOptions {
    offset,
    ..ReadOptions::default()
  };
  read(&path, &options).unwrap().text
}

#[test]
fn the_parts_together_are_the_file() {
  let whole = (0..5000).map(|n| n.to_string()).collect::<Vec<_>>().join(" ä\n");
  let (_dir, path) = file("a.txt", &whole);
  let mut options = ReadOptions {
    max_chars: Some(777),
    overlap: 10,
    ..ReadOptions::default()
  };
  let mut read_so_far = String::new();
  loop {
    let part = read(&path, &options).unwrap();
    assert!(read_so_far.ends_with(&part.before));
    assert_eq!(part.before.is_empty(), read_so_far.is_empty());
    read_so_far.push_str(&part.text);
    let rest = whole.strip_prefix(&read_so_far).unwrap();
    assert!(rest.starts_with(&part.after));
    let Some(next) = part.next else {
      assert_eq!(rest, "");
      break;
    };
    (options.from, options.offset) = (Some(next.from), next.offset);
  }
  assert_eq!(read_so_far, whole);
}

#[test]
fn a_pdf_is_read_page_by_page() {
  let pages = [
    "BT /F 12 Tf 72 700 Td (Invoice 2041) Tj 0 -20 Td (Total) Tj 200 0 Td (1,284.50 EUR) Tj ET",
    "BT /F 12 Tf 72 700 Td (The ) Tj (end) Tj ET",
  ];
  let (_dir, path) = file("whatever", pdf::pages(&pages).unwrap());
  let part = read(&path, &ReadOptions::default()).unwrap();
  assert_eq!((part.kind, part.pages, part.next), (Kind::Pdf, Some(2), None));
  assert_eq!(
    part.text,
    "--- page 1 of 2 ---\nInvoice 2041\nTotal\t1,284.50 EUR\n\n--- page 2 of 2 ---\nThe end\n"
  );
  let second = ReadOptions {
    from: Some(2),
    ..ReadOptions::default()
  };
  assert_eq!(read(&path, &second).unwrap().text, "--- page 2 of 2 ---\nThe end\n");
  let third = ReadOptions {
    from: Some(3),
    ..ReadOptions::default()
  };
  assert_eq!(
    read(&path, &third).unwrap_err().to_string(),
    "there is no page 3: the PDF has 2"
  );
}

#[test]
fn a_pdf_without_text_is_read_as_empty_pages() {
  let (_dir, path) = file("a.pdf", pdf::doubling(8).unwrap());
  let part = read(&path, &ReadOptions::default()).unwrap();
  assert_eq!(part.text, "--- page 1 of 1 ---\n");
}

#[test]
fn a_file_without_text_says_what_it_is() {
  let (_dir, path) = file("a.xlsx", b"PK\x03\x04\0\0\0\0");
  let error = read(&path, &ReadOptions::default()).unwrap_err().to_string();
  assert!(error.contains("ZIP archive"), "{error}");
  let (_dir, path) = file("a.pdf", "%PDF-1.7\nnothing of one");
  let error = read(&path, &ReadOptions::default()).unwrap_err().to_string();
  assert!(error.contains("the PDF"), "{error}");
}
