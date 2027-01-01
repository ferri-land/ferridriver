//! The text of a PDF, in the order its pages draw it.
//!
//! A PDF has glyphs at positions and no spaces, lines or cells. Where one
//! glyph ends and the next begins says which of them was meant.

use std::path::Path;

use hayro_interpret::font::GlyphRun;
use hayro_interpret::hayro_cmap::BfString;
use hayro_interpret::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro_interpret::kurbo::{Affine, BezPath, Point, Rect, Vec2};
use hayro_interpret::{
  BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache,
  InterpreterSettings, SoftMask, interpret_page,
};
use unicode_normalization::char::decompose_compatible;

use crate::ReadError;
use crate::part::Window;

/// What a glyph's own space counts an em as.
const EM: f64 = 1000.0;

/// The text of `path` from `page` on. Answers how many pages it has.
pub(crate) fn read(path: &Path, page: usize, window: &mut Window) -> Result<usize, ReadError> {
  let pdf = Pdf::new(std::fs::read(path)?).map_err(|error| {
    ReadError::Unreadable(
      match error {
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) => "the PDF needs a password",
        LoadPdfError::Decryption(_) => "the PDF is encrypted in a way that is not supported",
        LoadPdfError::Invalid => "the PDF is damaged",
      }
      .to_owned(),
    )
  })?;
  let pages = pdf.pages();
  let count = pages.len();
  if count == 0 {
    return Err(ReadError::Unreadable("the PDF has no pages".to_owned()));
  }
  if page > count {
    return Err(ReadError::OutOfRange(format!(
      "there is no page {page}: the PDF has {count}"
    )));
  }
  let cache = InterpreterCache::new();
  for (index, page) in pages.iter().enumerate().skip(page - 1) {
    let heading = format!(
      "{}--- page {} of {count} ---\n",
      if window.is_empty() { "" } else { "\n" },
      index + 1
    );
    if window.push(&heading).is_break() {
      break;
    }
    let bounds = Rect::new(f64::MIN, f64::MIN, f64::MAX, f64::MAX);
    let mut context = Context::new(
      Affine::IDENTITY,
      bounds,
      &cache,
      pdf.xref(),
      InterpreterSettings::default(),
    );
    let mut text = PageText { window, last: None };
    interpret_page(page, &mut context, &mut text);
    if text.last.is_some() && window.push_char('\n').is_break() {
      break;
    }
  }
  Ok(count)
}

struct Last {
  /// Where the glyph after it is, when nothing is between them.
  end: Point,
  /// The way the line runs, of length one.
  along: Vec2,
  em: f64,
}

struct PageText<'w> {
  window: &'w mut Window,
  last: Option<Last>,
}

impl PageText<'_> {
  fn glyph(&mut self, placed: Affine, advance: f64, text: &str) {
    let origin = placed.translation().to_point();
    let [a, b, c, d, ..] = placed.as_coeffs();
    let em = c.hypot(d) * EM;
    let along = Vec2::new(a, b);
    let along = if along.hypot() > 0.0 {
      along / along.hypot()
    } else {
      Vec2::new(1.0, 0.0)
    };
    if let Some(last) = &self.last {
      let moved = origin - last.end;
      let (forward, aside) = (moved.dot(last.along), moved.cross(last.along));
      let em = em.min(last.em).max(f64::MIN_POSITIVE);
      let between = if aside.abs() > 0.5 * em {
        Some('\n')
      } else if forward.abs() > em {
        Some('\t')
      } else if forward > 0.15 * em {
        Some(' ')
      } else {
        None
      };
      if let Some(between) = between.filter(|_| !text.starts_with(char::is_whitespace)) {
        let _ = self.window.push_char(between);
      }
    }
    for character in text.chars().filter(|character| !character.is_control()) {
      plain(character, |character| {
        let _ = self.window.push_char(character);
      });
    }
    self.last = Some(Last {
      end: origin + Vec2::new(a, b) * advance,
      along,
      em,
    });
  }
}

/// The letters a font's ready-made shape stands for: `fi` for the ligature,
/// the letter for the form it takes at the end of a word.
fn plain(character: char, mut each: impl FnMut(char)) {
  match character {
    '\u{2e80}'..='\u{2fdf}' | '\u{f900}'..='\u{fdff}' | '\u{fe70}'..='\u{fefe}' => {
      decompose_compatible(character, each);
    },
    _ => each(character),
  }
}

impl<'a> Device<'a> for PageText<'_> {
  fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
    for glyph in run.glyphs() {
      let advance = match &**glyph {
        hayro_interpret::font::Glyph::Outline(glyph) => glyph.advance_width(),
        hayro_interpret::font::Glyph::Type3(glyph) => glyph.advance_width(),
      };
      let text = match glyph.as_unicode() {
        Some(BfString::Char(character)) => character.to_string(),
        Some(BfString::String(text)) => text,
        None => '\u{fffd}'.to_string(),
      };
      self.glyph(
        props.transform * glyph.transform(),
        advance.map_or(EM / 2.0, f64::from),
        &text,
      );
    }
  }

  fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
  fn push_clip_path(&mut self, _: &ClipPath) {}
  fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
  fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
  fn pop_clip(&mut self) {}
  fn pop_transparency_group(&mut self) {}
}
