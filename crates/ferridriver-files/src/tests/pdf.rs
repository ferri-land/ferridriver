//! Writes small PDF files, good and bad.

use std::io::Write as _;

fn stream(dictionary: &str, content: &[u8]) -> std::io::Result<Vec<u8>> {
  let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
  encoder.write_all(content)?;
  let packed = encoder.finish()?;
  let mut object = format!("<<{dictionary}/Filter/FlateDecode/Length {}>>\nstream\n", packed.len()).into_bytes();
  object.extend(packed);
  object.extend(b"\nendstream");
  Ok(object)
}

fn document(objects: &[Vec<u8>]) -> Vec<u8> {
  let mut file = b"%PDF-1.7\n".to_vec();
  let mut offsets = Vec::new();
  for (index, object) in objects.iter().enumerate() {
    offsets.push(file.len());
    file.extend(format!("{} 0 obj\n", index + 1).bytes());
    file.extend(object);
    file.extend(b"\nendobj\n");
  }
  let table = file.len();
  file.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
  for offset in offsets {
    file.extend(format!("{offset:010} 00000 n \n").bytes());
  }
  let size = objects.len() + 1;
  file.extend(format!("trailer\n<</Size {size}/Root 1 0 R>>\nstartxref\n{table}\n%%EOF\n").bytes());
  file
}

/// A PDF with a page for each of these contents, in Helvetica as `/F`.
pub(crate) fn pages(contents: &[impl AsRef<[u8]>]) -> std::io::Result<Vec<u8>> {
  let kids = (0..contents.len())
    .map(|index| format!("{} 0 R", 4 + 2 * index))
    .collect::<Vec<_>>()
    .join(" ");
  let mut objects = vec![
    b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
    format!("<</Type/Pages/Kids[{kids}]/Count {}>>", contents.len()).into_bytes(),
    b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_vec(),
  ];
  for (index, content) in contents.iter().enumerate() {
    objects.push(
      format!(
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F 3 0 R>>>>/Contents {} 0 R>>",
        5 + 2 * index
      )
      .into_bytes(),
    );
    objects.push(stream("", content.as_ref())?);
  }
  Ok(document(&objects))
}

/// A page that draws a form that draws another twice, and so on: two to the
/// power of `deep` in all.
pub(crate) fn doubling(deep: usize) -> std::io::Result<Vec<u8>> {
  let mut objects = vec![
    b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
    b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
    b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</XObject<</X 5 0 R>>>>/Contents 4 0 R>>".to_vec(),
    stream("", b"/X Do")?,
  ];
  for level in 0..deep {
    let inner = 6 + level;
    objects.push(stream(
      &format!("/Type/XObject/Subtype/Form/BBox[0 0 612 792]/Resources<</XObject<</X {inner} 0 R>>>>"),
      b"/X Do /X Do",
    )?);
  }
  objects.push(stream("/Type/XObject/Subtype/Form/BBox[0 0 612 792]", b"")?);
  Ok(document(&objects))
}
