use pulldown_cmark::{Event, Options, Parser, Tag as Md, TagEnd};

use super::{LinkStyle, PageText, RenderOptions};

/// A capture from its lines. A tag that starts with a small letter is in the line, and
/// one after `^` is a block.
fn page(lines: &[&str]) -> PageText {
  let capture: Vec<String> = lines
    .iter()
    .map(|line| match line.split_at_checked(1) {
      Some(("^", tag)) => format!("+1{tag}"),
      Some(("~", tag)) => format!("+0{tag}"),
      Some(("&", tag)) => format!("+2{tag}"),
      _ => (*line).to_owned(),
    })
    .collect();
  PageText::new(capture.join("\n"), "https://example.com/page".to_owned())
}

fn markdown(lines: &[&str]) -> String {
  page(lines).markdown(RenderOptions::default()).0
}

/// The text of Markdown as a reader sees it, with the marks it found.
fn rendered(markdown: &str) -> (String, Vec<&'static str>) {
  let mut text = String::new();
  let mut marks = Vec::new();
  for event in Parser::new_ext(
    markdown,
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS,
  ) {
    match event {
      Event::Text(more) => text.push_str(&more),
      Event::Code(more) => {
        marks.push("code");
        text.push_str(&more);
      },
      Event::SoftBreak | Event::HardBreak | Event::End(TagEnd::Paragraph) => text.push('\n'),
      Event::InlineHtml(html) => marks.push(match &*html {
        "<strong>" => "strong",
        "<em>" => "em",
        "<del>" => "del",
        "</strong>" | "</em>" | "</del>" => continue,
        _ => "html",
      }),
      Event::Html(_) => marks.push("html"),
      Event::Rule => marks.push("rule"),
      Event::TaskListMarker(_) => marks.push("task"),
      Event::Start(tag) => marks.push(match tag {
        Md::Paragraph => continue,
        Md::Strong => "strong",
        Md::Emphasis => "em",
        Md::Strikethrough => "del",
        Md::Link { .. } => "link",
        Md::Image { .. } => "image",
        Md::Heading { .. } => "heading",
        Md::List(_) => "list",
        Md::Item => "item",
        Md::BlockQuote(_) => "quote",
        Md::CodeBlock(_) => "fence",
        Md::Table(_) => "table",
        _ => "other",
      }),
      _ => {},
    }
  }
  (text.trim().to_owned(), marks)
}

/// Numbers that look random and are the same each time.
struct Dice(u64);

impl Dice {
  fn roll(&mut self, sides: usize) -> usize {
    self.0 ^= self.0 << 13;
    self.0 ^= self.0 >> 7;
    self.0 ^= self.0 << 17;
    usize::try_from(self.0 >> 33).unwrap_or(0) % sides
  }
}

const PIECES: &[&str] = &[
  "a",
  "word",
  " ",
  " ",
  "*",
  "**",
  "_",
  "__",
  "`",
  "``",
  "~",
  "~~",
  "[",
  "]",
  "(",
  ")",
  "<",
  ">",
  "&",
  "&amp;",
  "&lt;",
  "\\",
  "|",
  "#",
  "# ",
  "- ",
  "-",
  "+ ",
  "1. ",
  "1)",
  "12",
  "=",
  "===",
  "---",
  ":",
  "!",
  "![",
  "](",
  "]:",
  "<b>",
  "</b>",
  "<!--",
  "http://example.com/a_b",
  ".",
  ",",
  "“",
  "”",
  "中文",
  "。",
  "é",
  "[x] ",
  "[ ] ",
  "~~~",
  "```",
  "\"",
  "'",
  "{",
  "$",
];

fn text_of(dice: &mut Dice, most: usize) -> String {
  let count = 1 + dice.roll(most);
  let text: String = (0..count).map(|_| PIECES[dice.roll(PIECES.len())]).collect();
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn whatever_a_page_says_reads_the_same_in_markdown() {
  let mut dice = Dice(0x5eed_1234_5678_9abc);
  for _ in 0..40_000 {
    let text = text_of(&mut dice, 9);
    if text.is_empty() {
      continue;
    }
    let markdown = markdown(&["^p", &format!("\"{text}"), "-"]);
    let (read, marks) = rendered(&markdown);
    assert_eq!(read, text, "as {markdown:?}");
    assert!(marks.is_empty(), "{text:?} became {marks:?} as {markdown:?}");
  }
}

#[test]
fn text_in_a_list_and_a_table_reads_the_same_too() {
  let mut dice = Dice(0x0dd_ba11);
  for _ in 0..20_000 {
    let (one, two) = (text_of(&mut dice, 6), text_of(&mut dice, 6));
    if one.is_empty() || two.is_empty() {
      continue;
    }
    let (first, second) = (format!("\"{one}"), format!("\"{two}"));
    let list = markdown(&["^ul", "^li", &first, "-", "^li", &second, "-", "-"]);
    let (read, marks) = rendered(&list);
    assert_eq!(read, format!("{one}{two}"), "as {list:?}");
    assert_eq!(marks, ["list", "item", "item"], "{list:?}");

    let table = markdown(&[
      "^table", "^tr", "^th", &first, "-", "^th", &second, "-", "-", "^tr", "^td", &second, "-", "^td", &first, "-",
      "-", "-",
    ]);
    let (read, _) = rendered(&table);
    assert_eq!(read, format!("{one}{two}{two}{one}"), "as {table:?}");
  }
}

#[test]
fn marks_hold_wherever_they_begin_and_end() {
  let mut dice = Dice(0xfeed_beef);
  for _ in 0..40_000 {
    let mut parts = Vec::new();
    for _ in 0..=dice.roll(3) {
      let text = text_of(&mut dice, 3);
      parts.push((
        ["", "strong", "em", "del"][dice.roll(4)],
        format!("{}{text}{}", [" ", ""][dice.roll(2)], [" ", ""][dice.roll(2)]),
      ));
    }
    let mut lines = vec!["^p".to_owned()];
    for (mark, text) in &parts {
      if mark.is_empty() {
        lines.push(format!("\"{text}"));
      } else {
        lines.extend([format!("~{mark}"), format!("\"{text}"), "-".to_owned()]);
      }
    }
    lines.push("-".to_owned());
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let markdown = markdown(&lines);
    let said: String = parts.iter().map(|(_, text)| text.as_str()).collect();
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    let (read, marks) = rendered(&markdown);
    assert_eq!(read, said, "{parts:?} as {markdown:?}");
    assert!(
      marks.iter().all(|mark| ["strong", "em", "del"].contains(mark)),
      "{parts:?} as {markdown:?}: {marks:?}"
    );
    for (mark, text) in &parts {
      assert!(
        mark.is_empty() || text.trim().is_empty() || marks.contains(mark),
        "{parts:?} as {markdown:?} lost {mark}"
      );
    }
  }
}

#[test]
fn space_goes_outside_of_marks_and_shows_once() {
  let text = markdown(&["^p", "\"One", "~b", "\" two ", "-", "\" three", "~i", "-", "\".", "-"]);
  assert_eq!(text, "One **two** three.");
  assert_eq!(
    markdown(&["^p", "~b", "\"a", "-", "~b", "\"b", "-", "\"c", "-"]),
    "**ab**c"
  );
}

#[test]
fn a_mark_that_would_not_read_as_one_is_written_as_html() {
  assert_eq!(
    markdown(&["^p", "\"请先", "~strong", "\"“打开”", "-", "\"阀门", "-"]),
    "请先<strong>“打开”</strong>阀门"
  );
}

#[test]
fn a_mark_around_blocks_goes_on_in_each() {
  assert_eq!(
    markdown(&["~b", "^p", "\"a", "-", "^p", "\"b", "-", "-"]),
    "**a**\n\n**b**"
  );
}

#[test]
fn lists_nest_by_their_markers_and_open_up_only_for_gaps() {
  let list = markdown(&[
    "^ol", "@n3", "^li", "\"Open", "^ul", "^li", "\"One", "-", "^li", "\"Two", "-", "-", "-", "^li", "^p", "\"Close",
    "-", "^p", "\"Again", "-", "-", "^li", "-", "^li", "\"End", "-", "-", "^p", "\"After", "-",
  ]);
  assert_eq!(
    list,
    "3. Open\n   - One\n   - Two\n4. Close\n\n   Again\n\n5. End\n\nAfter"
  );
}

#[test]
fn lists_in_a_row_stay_apart() {
  let two = markdown(&["^ul", "^li", "\"a", "-", "-", "^ul", "^li", "\"b", "-", "-"]);
  assert_eq!(two, "- a\n\n* b");
}

#[test]
fn a_task_shows_its_box_and_text_that_looks_like_one_does_not() {
  let list = markdown(&[
    "^ul",
    "^li",
    "~input",
    "@k1",
    "-",
    "\" Done",
    "-",
    "^li",
    "^p",
    "~input",
    "@k0",
    "-",
    "\" Open",
    "-",
    "-",
    "^li",
    "\"[x] text",
    "-",
    "-",
  ]);
  assert_eq!(list, "- [x] Done\n- [ ] Open\n- \\[x] text");
}

#[test]
fn quotes_mark_every_line_of_what_they_hold() {
  let quote = markdown(&[
    "^blockquote",
    "^p",
    "\"a",
    "-",
    "^pre",
    "'x\r\ry",
    "-",
    "^ul",
    "^li",
    "\"b",
    "-",
    "-",
    "-",
  ]);
  assert_eq!(quote, "> a\n>\n> ```\n> x\n>\n> y\n> ```\n>\n> - b");
}

#[test]
fn the_gap_between_a_list_and_a_quote_belongs_to_neither() {
  let page = markdown(&["^ul", "^li", "\"a", "-", "-", "^blockquote", "^p", "\"b", "-", "-"]);
  assert_eq!(page, "- a\n\n> b");
}

#[test]
fn code_keeps_its_lines_its_language_and_its_backticks() {
  let code = markdown(&["^pre", "~code", "@grust", "'fn a() {\r  b();\r}\r", "-", "-"]);
  assert_eq!(code, "```rust\nfn a() {\n  b();\n}\n```");
  assert_eq!(markdown(&["^pre", "'```\rx\r```", "-"]), "````\n```\nx\n```\n````");
  assert_eq!(
    markdown(&[
      "^pre", "^div", "'a", "-", "'\r", "^div", "-", "'\r", "^div", "'b", "-", "-"
    ]),
    "```\na\n\nb\n```"
  );
  assert_eq!(
    markdown(&["^p", "~code", "\"a`b", "-", "\" ", "~code", "\"`", "-", "-"]),
    "``a`b`` `` ` ``"
  );
}

#[test]
fn links_are_written_as_asked() {
  let lines = [
    "^p",
    "~a",
    "@hhttps://example.com/a",
    "\"one",
    "-",
    "\" ",
    "~a",
    "@hhttps://example.com/a",
    "\"two",
    "-",
    "\" ",
    "~a",
    "@hhttps://example.com/b(c",
    "\"three",
    "-",
    "-",
  ];
  let write = |links| {
    let options = RenderOptions {
      links,
      ..RenderOptions::default()
    };
    page(&lines).markdown(options).0
  };
  assert_eq!(
    write(LinkStyle::Inline),
    "[one](https://example.com/a) [two](https://example.com/a) [three](https://example.com/b%28c)"
  );
  assert_eq!(
    write(LinkStyle::Reference),
    "[one][1] [two][1] [three][2]\n\n[1]: https://example.com/a\n[2]: https://example.com/b%28c"
  );
  assert_eq!(write(LinkStyle::None), "one two three");
}

#[test]
fn a_card_links_its_heading_and_a_heading_drops_its_own_address() {
  let card = markdown(&[
    "^a",
    "@h/p/1",
    "^div",
    "~img",
    "@h/k.jpg",
    "@lKettle",
    "-",
    "-",
    "^h3",
    "\"Steel kettle",
    "-",
    "^p",
    "\"Boils.",
    "-",
    "-",
  ]);
  assert_eq!(card, "![Kettle](/k.jpg)\n\n### [Steel kettle](/p/1)\n\nBoils.");
  let heading = markdown(&[
    "^h2",
    "~a",
    "@hhttps://example.com/page#usage",
    "\"Usage",
    "-",
    "~a",
    "@hhttps://example.com/page#usage",
    "\"¶",
    "-",
    "-",
  ]);
  assert_eq!(heading, "## Usage");
  let icon = markdown(&["^p", "~a", "@hhttps://example.com/", "@lHome", "-", "-"]);
  assert_eq!(icon, "[Home](https://example.com/)");
}

#[test]
fn tables_repeat_what_spans_rows_and_pad_what_spans_columns() {
  let table = [
    "^table", "^thead", "^tr", "^th", "\"Team", "-", "^th", "@x2", "\"Score", "-", "-", "-", "^tbody", "^tr", "^td",
    "@y2", "\"Red", "-", "^td", "\"1", "-", "^td", "\"2", "-", "-", "^tr", "^td", "\"3", "-", "^td", "\"a|b", "-", "-",
    "-", "-",
  ];
  assert_eq!(
    markdown(&table),
    "| Team | Score |  |\n| --- | --- | --- |\n| Red | 1 | 2 |\n| Red | 3 | a\\|b |"
  );
  let read = page(&table).tables(false, 10, 1);
  assert_eq!(read[0].headers, ["Team", "Score", ""]);
  assert_eq!(read[0].rows, [["Red", "1", "2"]]);
  assert!(read[0].truncated);
  assert_eq!(
    page(&table).tables(false, 10, 10)[0].to_csv(),
    "Team,Score,\r\nRed,1,2\r\nRed,3,a|b\r\n"
  );
}

#[test]
fn a_page_can_not_claim_more_cells_than_there_is_room_for() {
  let mut lines = vec!["^table".to_owned()];
  for _ in 0..200 {
    lines.extend(["^tr", "^td", "@x100000", "@y100000", "\"a", "-", "^td", "\"b", "-", "-"].map(str::to_owned));
  }
  lines.push("-".to_owned());
  let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
  assert!(markdown(&lines).len() < 5_000_000);
}

#[test]
fn a_budget_ends_the_output_between_blocks() {
  let mut lines = Vec::new();
  let paragraph = format!("\"{}", "word ".repeat(20));
  for _ in 0..10 {
    lines.extend(["^p", &paragraph, "-"]);
  }
  let options = RenderOptions {
    max_chars: Some(250),
    ..RenderOptions::default()
  };
  let (cut, was_cut) = page(&lines).markdown(options);
  assert!(was_cut);
  let whole = "word ".repeat(20).trim_end().to_owned();
  assert_eq!(cut, format!("{whole}\n\n{whole}\n\n[Cut here: the page goes on]"));

  let code = format!("'{}", "line\r".repeat(200));
  let (cut, was_cut) = page(&["^pre", &code, "-"]).markdown(options);
  assert!(was_cut && cut.len() < 330, "{cut}");
  assert!(
    cut.starts_with("```\nline\n") && cut.contains("\n```\n\n[Cut here"),
    "{cut}"
  );
}

#[test]
fn text_says_the_same_without_marks() {
  let lines = [
    "^h1",
    "\"Title",
    "-",
    "^p",
    "\"a * ",
    "~b",
    "\"b",
    "-",
    "\" ",
    "~a",
    "@hhttps://example.com/",
    "\"c",
    "-",
    "-",
    "^ul",
    "^li",
    "\"one",
    "-",
    "-",
    "^table",
    "^tr",
    "^th",
    "\"x",
    "-",
    "^th",
    "\"y",
    "-",
    "-",
    "^tr",
    "^td",
    "\"1",
    "-",
    "^td",
    "\"2",
    "-",
    "-",
    "-",
  ];
  assert_eq!(
    page(&lines).text(RenderOptions::default()).0,
    "Title\n\na * b c\n\n- one\n\nx\ty\n1\t2"
  );
}

#[test]
fn the_main_content_is_what_is_left_without_the_site_around_it() {
  let paragraph = format!("\"{}", "A sentence that says something about it. ".repeat(6));
  let lines = [
    "^div",
    "^header",
    "^nav",
    "~a",
    "@hhttps://example.com/",
    "\"Home",
    "-",
    "-",
    "-",
    "^h1",
    "\"The title",
    "-",
    "^div",
    "@cstory-body",
    "^p",
    &paragraph,
    "-",
    "^div",
    "@cad-slot",
    "\"Buy this",
    "-",
    "^p",
    &paragraph,
    "-",
    "-",
    "^div",
    "@csidebar has-shadow",
    "^p",
    "\"Read also",
    "-",
    "-",
    "^footer",
    "\"Copyright",
    "-",
    "-",
  ];
  let options = RenderOptions {
    main: true,
    ..RenderOptions::default()
  };
  let (main, _) = page(&lines).markdown(options);
  assert!(main.starts_with("# The title\n\nA sentence"), "{main}");
  for noise in ["Home", "Buy this", "Read also", "Copyright"] {
    assert!(!main.contains(noise), "{noise} in {main}");
  }
}

#[test]
fn links_know_where_they_are_and_whether_they_stay() {
  let links = page(&[
    "^nav",
    "~a",
    "@hhttps://example.com/docs",
    "\"Docs",
    "-",
    "-",
    "^p",
    "~a",
    "@hhttps://other.example.com/",
    "~img",
    "@h/x.png",
    "@lOther",
    "-",
    "-",
    "~a",
    "@hhttps://example.com/docs",
    "\"Docs",
    "-",
    "-",
  ])
  .links(false);
  let seen: Vec<_> = links
    .iter()
    .map(|link| (link.text.as_str(), link.internal, link.region.as_str()))
    .collect();
  assert_eq!(seen, [("Docs", true, "nav"), ("Other", false, "main")]);
}

#[test]
fn the_text_of_one_element_is_without_the_mark_of_its_list() {
  assert_eq!(page(&["^li", "\"one", "-"]).text_inside(), "one");
  assert_eq!(page(&["\"$39.00"]).text_inside(), "$39.00");
  assert_eq!(page(&["~img", "@h/a.png", "@lName", "-"]).text_inside(), "Name");
  assert_eq!(page(&["^p", "\"a", "-", "^p", "\"b", "-"]).text_inside(), "a\n\nb");
}

#[test]
fn a_table_that_arranges_a_page_reads_as_what_is_in_it() {
  let list = markdown(&[
    "^table",
    "^tr",
    "&td",
    "\"1.",
    "-",
    "&td",
    "-",
    "&td",
    "~a",
    "@hhttps://example.com/1",
    "\"First",
    "-",
    "-",
    "-",
    "^tr",
    "&td",
    "@x2",
    "-",
    "&td",
    "\"12 points",
    "-",
    "-",
    "^tr",
    "&td",
    "\"2.",
    "-",
    "&td",
    "-",
    "&td",
    "~a",
    "@hhttps://example.com/2",
    "\"Second",
    "-",
    "-",
    "-",
    "^tr",
    "&td",
    "@x2",
    "-",
    "&td",
    "\"7 points",
    "-",
    "-",
    "-",
  ]);
  assert_eq!(
    list,
    "1\\. [First](https://example.com/1)\n\n12 points\n\n2\\. [Second](https://example.com/2)\n\n7 points"
  );
}

#[test]
fn a_document_of_text_is_itself() {
  assert_eq!(markdown(&["^source", "'# A\r\r* b_c\r  d\r", "-"]), "# A\n\n* b_c\n  d");
}
