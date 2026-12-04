use homestead_core::Id;
use homestead_document::{
    Align, Block, BlockKind, Document, Highlight, Inline, ListItem, Marks, NoteKind,
};

use crate::{blocks_to_markdown, canonical_blocks, markdown_to_blocks, same_content};

fn run(text: &str, marks: Marks) -> Inline {
    Inline {
        id: Id::new(),
        text: text.into(),
        marks,
    }
}

fn paragraph(inlines: Vec<Inline>) -> Block {
    Block {
        id: Id::new(),
        kind: BlockKind::Paragraph { inlines },
    }
}

fn bold() -> Marks {
    Marks {
        bold: true,
        ..Marks::default()
    }
}

/// Write, read, and check that nothing changed; then check that writing the
/// result gives the same file.
fn assert_round_trip(blocks: &[Block]) -> String {
    let wanted = canonical_blocks(blocks);
    let text = blocks_to_markdown(blocks);
    let read = markdown_to_blocks(&text);
    assert!(
        same_content(&wanted, &read),
        "not the same after reading back.\nfile:\n{text}\nwanted: {wanted:#?}\nread: {read:#?}"
    );
    assert_eq!(blocks_to_markdown(&read), text, "the second write differs");
    text
}

#[test]
fn a_scene_reads_as_plain_markdown() {
    let mut document = Document::new(Id::new());
    document.replace_html(concat!(
        "<h2>The Harbor</h2>",
        "<p>Mara ran for the <strong>north</strong> quay. <em>Not again</em>, she thought.</p>",
        "<p>“Wait,” said the pilot.<br>Nobody waited.</p>",
        "<blockquote>Tide tables are a promise.</blockquote>",
        "<ul><li>rope</li><li>lantern</li></ul>",
        "<hr>",
        "<p>See <a href=\"https://example.com/tides\">the tables</a>.</p>",
    ));
    let text = assert_round_trip(&document.blocks);
    assert_eq!(
        text,
        concat!(
            "## The Harbor\n\n",
            "Mara ran for the **north** quay. *Not again*, she thought.\n\n",
            "“Wait,” said the pilot.\\\nNobody waited.\n\n",
            "> Tide tables are a promise.\n\n",
            "- rope\n- lantern\n\n",
            "* * *\n\n",
            "See [the tables](https://example.com/tides).\n",
        )
    );
}

#[test]
fn notes_and_highlights_use_critic_markup() {
    let note = |text: &str, kind, resolved, highlight| Marks {
        comment: Some(text.into()),
        comment_kind: kind,
        comment_resolved: resolved,
        highlight,
        ..Marks::default()
    };
    let blocks = vec![
        paragraph(vec![
            run("The ", Marks::default()),
            run("harbor", note("which one?", NoteKind::Question, false, None)),
            run(" was ", Marks::default()),
            run(
                "quiet",
                Marks {
                    highlight: Some(Highlight::Yellow),
                    ..Marks::default()
                },
            ),
            run(" and ", Marks::default()),
            run(
                "cold",
                Marks {
                    highlight: Some(Highlight::Green),
                    ..Marks::default()
                },
            ),
            run(".", Marks::default()),
        ]),
        paragraph(vec![
            run("Too long.", note("cut", NoteKind::Revise, true, Some(Highlight::Yellow))),
            run(" ", Marks::default()),
            run("Fine.", note("Question: is it?", NoteKind::Comment, false, None)),
        ]),
    ];
    let text = assert_round_trip(&blocks);
    assert_eq!(
        text,
        concat!(
            "The {==harbor==}{>>Question: which one?<<} was {==quiet==} and {==cold==}{.green}.\n\n",
            "{==Too long.==}{.yellow}{>>(resolved) Revise: cut<<} ",
            "{==Fine.==}{>>Comment: Question: is it?<<}\n",
        )
    );
}

/// For a reader: open notes become footnotes, with their kind; resolved
/// notes, highlights, and empty paragraphs are left out.
#[test]
fn footnote_style_shows_a_reader_only_the_open_notes() {
    let note = |text: &str, kind, resolved| Marks {
        comment: Some(text.into()),
        comment_kind: kind,
        comment_resolved: resolved,
        highlight: Some(Highlight::Green),
        ..Marks::default()
    };
    let blocks = vec![
        paragraph(vec![
            run("The ", Marks::default()),
            run("harbor", note("which one?", NoteKind::Question, false)),
            run(" and ", Marks::default()),
            run("quay", note("done", NoteKind::Comment, true)),
            run(".", Marks::default()),
        ]),
        Block::paragraph(""),
        Block {
            id: Id::new(),
            kind: BlockKind::Code {
                inlines: vec![run("let x = 1;", Marks::default())],
            },
        },
    ];
    assert_eq!(
        crate::write_markdown(&blocks, crate::NoteStyle::Footnotes),
        "The harbor[^1] and quay.\n\n```\nlet x = 1;\n```\n\n[^1]: Question: which one?\n"
    );
}

#[test]
fn a_note_over_text_that_is_partly_formatted_is_still_one_note() {
    let noted = Marks {
        comment: Some("check".into()),
        ..Marks::default()
    };
    let blocks = vec![paragraph(vec![
        run("harbor ", noted.clone()),
        run(
            "was",
            Marks {
                bold: true,
                highlight: Some(Highlight::Yellow),
                ..noted.clone()
            },
        ),
        run(
            " quiet",
            Marks {
                highlight: Some(Highlight::Yellow),
                ..Marks::default()
            },
        ),
    ])];
    let text = assert_round_trip(&blocks);
    assert_eq!(
        text,
        "{==harbor ==}{>>check<<}{==**was**==}{.yellow}{>>check<<}{== quiet==}\n"
    );
    let mut document = Document::new(Id::new());
    document.blocks = markdown_to_blocks(&text);
    let items = document.review_items();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].text, "harbor was");
    assert_eq!(items[1].text, "was quiet");
}

#[test]
fn what_the_writer_typed_is_never_read_as_formatting() {
    for line in [
        "# not a heading",
        "- not a list",
        "+ nor this",
        "1. not numbered",
        "12) nor this",
        "> not a quote",
        "---",
        "***",
        "* * *",
        "```",
        "<br>",
        "<u>not underlined</u>",
        "a *star* and _underscore_ and `tick`",
        "[not](a link) and {==not==} a {>>note<<}",
        "x == y ~~ z",
        "AT&T &amp; &#32; &nbsp; & alone",
        "  two leading spaces and two trailing  ",
        "\tTab first",
        "back\\slash and a last one\\",
        "= alone",
        "a ~tilde~ pair",
        "",
        " ",
    ] {
        let blocks = vec![paragraph(vec![run(line, Marks::default())])];
        let text = assert_round_trip(&blocks);
        let read = markdown_to_blocks(&text);
        let BlockKind::Paragraph { inlines } = &read[0].kind else {
            panic!("{line:?} was read as {:?}", read[0].kind);
        };
        let back: String = inlines.iter().map(|inline| inline.text.as_str()).collect();
        assert_eq!(back, line);
        assert!(inlines.iter().all(|inline| inline.marks == Marks::default()));
    }
}

#[test]
fn formatting_keeps_off_the_spaces_at_its_edges() {
    let blocks = vec![paragraph(vec![
        run("a", Marks::default()),
        run(" bold ", bold()),
        run("b", Marks::default()),
    ])];
    assert_eq!(assert_round_trip(&blocks), "a **bold** b\n");

    // Underline does cover its spaces: the line under a space can be seen.
    let underline = Marks {
        underline: true,
        ..Marks::default()
    };
    let blocks = vec![paragraph(vec![run(" under ", underline)])];
    assert_eq!(assert_round_trip(&blocks), "<u> under </u>\n");
}

#[test]
fn a_line_break_at_the_end_of_a_block_is_dropped() {
    let blocks = vec![
        Block::paragraph("line\n"),
        Block::paragraph("\n\n"),
        Block::heading(2, "Title\n"),
    ];
    assert_eq!(assert_round_trip(&blocks), "line\n\n<br>\n\n## Title\n");
}

#[test]
fn bold_and_italic_change_in_every_order() {
    let marks = |bold, italic| Marks {
        bold,
        italic,
        ..Marks::default()
    };
    let states = [(false, false), (true, false), (false, true), (true, true)];
    for first in states {
        for second in states {
            for third in states {
                let blocks = vec![paragraph(vec![
                    run("a", marks(first.0, first.1)),
                    run("b", marks(second.0, second.1)),
                    run("c", marks(third.0, third.1)),
                ])];
                assert_round_trip(&blocks);
            }
        }
    }
}

#[test]
fn every_kind_of_block_round_trips_with_its_awkward_cases() {
    let item = |text: &str| ListItem {
        id: Id::new(),
        inlines: vec![Inline::text(text)],
        depth: 0,
        task: None,
    };
    let nested = |depth: u8, text: &str| ListItem {
        id: Id::new(),
        inlines: vec![Inline::text(text)],
        depth,
        task: None,
    };
    let task = |depth: u8, done: bool, text: &str| ListItem {
        id: Id::new(),
        inlines: vec![Inline::text(text)],
        depth,
        task: Some(done),
    };
    let list = |ordered, items: Vec<ListItem>| Block {
        id: Id::new(),
        kind: BlockKind::List { ordered, items },
    };
    let image = |src: &str, alt: &str| Block {
        id: Id::new(),
        kind: BlockKind::Image { src: src.into(), alt: alt.into() },
    };
    let code = |text: &str| Block {
        id: Id::new(),
        kind: BlockKind::Code {
            inlines: vec![Inline::text(text)],
        },
    };
    let blocks = vec![
        Block::heading(1, "C# and # marks #"),
        Block::heading(6, ""),
        Block {
            id: Id::new(),
            kind: BlockKind::Heading {
                level: 3,
                inlines: vec![Inline::text("two\nlines")],
            },
        },
        Block {
            id: Id::new(),
            kind: BlockKind::Quote {
                inlines: vec![Inline::text("first\n\n> third")],
            },
        },
        Block {
            id: Id::new(),
            kind: BlockKind::Quote {
                inlines: vec![Inline::text("")],
            },
        },
        // Two lists in a row stay two lists.
        list(false, vec![item("one"), item(""), item("- dash\nnext line")]),
        list(false, vec![item("another list")]),
        list(true, vec![item("first"), item("second")]),
        list(true, vec![item("again")]),
        // Nested items, in bullets and in numbers, and a level that steps back
        // more than one at once.
        list(false, vec![nested(0, "one"), nested(1, "inner"), nested(2, "deeper"), nested(0, "out")]),
        list(true, vec![nested(0, "first"), nested(1, "sub"), nested(1, "sub two"), nested(0, "second")]),
        // Tasks, open and done, nested, an empty one, and an item that only
        // looks like a task.
        list(false, vec![task(0, false, "open"), task(1, true, "done"), task(0, false, ""), item("[ ] not a task")]),
        list(true, vec![task(0, true, "numbered and done")]),
        // Pictures: words with Markdown in them, a path with a space, none.
        image("../attachments/a1/harbor.png", "The harbor *at* [dawn]"),
        image("attachments/my picture (1).jpg", ""),
        code("let x = 1;\n\n    indented *not italic*\n"),
        code(""),
        code("```\nfence inside\n````"),
        // Indented backticks inside the code do not end it.
        code(" ```\n   ````"),
        Block {
            id: Id::new(),
            kind: BlockKind::SceneBreak,
        },
        Block::paragraph(""),
        Block::paragraph("line\n\nafter a blank line"),
        Block::paragraph("\nstarts with a break"),
    ];
    let text = assert_round_trip(&blocks);
    assert!(text.contains("# C\\# and \\# marks \\#\n"));
    assert!(text.contains("- one\n-\n- \\- dash<br>next line\n\n+ another list\n"));
    assert!(text.contains("1. first\n2. second\n\n1) again\n"));
    assert!(text.contains("`````\n```\nfence inside\n````\n`````\n"));
}

#[test]
fn links_keep_any_address_and_code_blocks_drop_formatting() {
    for url in [
        "https://example.com/a_(b)",
        "notes page.html",
        "mailto:mara@example.com",
        "https://example.com/a\\b<c>",
    ] {
        let link = Marks {
            link: Some(url.into()),
            italic: true,
            ..Marks::default()
        };
        let blocks = vec![paragraph(vec![run("here", link), run(" after", Marks::default())])];
        let read = markdown_to_blocks(&assert_round_trip(&blocks));
        let BlockKind::Paragraph { inlines } = &read[0].kind else {
            panic!("expected a paragraph");
        };
        assert_eq!(inlines[0].marks.link.as_deref(), Some(url));
    }

    let blocks = vec![Block {
        id: Id::new(),
        kind: BlockKind::Code {
            inlines: vec![run("a", bold()), run("b", Marks::default())],
        },
    }];
    assert_eq!(assert_round_trip(&blocks), "```\nab\n```\n");
}

#[test]
fn hand_written_markdown_is_read_without_losing_text() {
    let read = markdown_to_blocks(concat!(
        "A line that was\nwrapped by hand, with *italic **and bold** inside* it.\r\n",
        "\n",
        "***\n",
        "\n",
        "* star item\n* second\n  carried on\n",
        "\n",
        "An unclosed [bracket, a lone {== and a <span>tag</span> stay.\n",
        "```\ncode with no end",
    ));
    let text = |index: usize| -> String {
        match &read[index].kind {
            BlockKind::Paragraph { inlines } | BlockKind::Code { inlines } => {
                inlines.iter().map(|inline| inline.text.as_str()).collect()
            }
            other => panic!("unexpected {other:?}"),
        }
    };
    assert_eq!(text(0), "A line that was wrapped by hand, with italic and bold inside it.");
    let BlockKind::Paragraph { inlines } = &read[0].kind else {
        unreachable!()
    };
    assert!(inlines.iter().any(|inline| inline.marks.bold && inline.marks.italic));
    assert!(matches!(read[1].kind, BlockKind::SceneBreak));
    let BlockKind::List { ordered: false, items } = &read[2].kind else {
        panic!("expected a list");
    };
    assert_eq!(items.len(), 2);
    assert_eq!(items[1].inlines[0].text, "second carried on");
    assert_eq!(
        text(3),
        "An unclosed [bracket, a lone {== and a <span>tag</span> stay."
    );
    assert_eq!(text(4), "code with no end");
    assert!(matches!(markdown_to_blocks("")[0].kind, BlockKind::Paragraph { .. }));
}

/// A small generator of repeatable pseudo-random numbers, so the test below
/// needs no extra dependency and fails the same way every time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % sides
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.roll(from.len())]
    }
}

const PIECES: &[&str] = &[
    "word", "Mara", " ", "  ", "\t", "\n", "é", "“quoted”", "—", ".", ",", "*", "**", "***", "_",
    "~", "~~", "=", "==", "{", "}", "{==", "==}", "{>>", "<<}", "{.green}", "[", "]", "](", "(",
    ")", "<", ">", "<u>", "</u>", "<br>", "\\", "\\\\", "#", "# ", "- ", "+ ", "1. ", "2) ", "> ",
    "---", "```", "`", "&", "&amp;", "&#32;", "&#x41;", "http://example.com", "|", "!", "\r",
    "</p>", "<p>", "<pre>", "</pre>", "<!--", "-->", "<script>", "\"", "'", "\u{a0}", "&nbsp;", "&lt;",
];
const LINKS: &[&str] = &[
    "https://example.com",
    "https://example.com/a_(b)",
    "notes page.html",
    "javascript:alert(1)",
    "",
];
const NOTES: &[&str] = &[
    "check the tide",
    "Question: really?",
    "(resolved) done",
    "two\nlines",
    "a <<} b {>> c",
    "back\\slash \\n",
    "   ",
];

fn random_inlines(dice: &mut Dice) -> Vec<Inline> {
    (0..dice.roll(6))
        .map(|_| {
            let text: String = (0..1 + dice.roll(4)).map(|_| dice.pick(PIECES)).collect();
            let mut marks = Marks {
                bold: dice.roll(3) == 0,
                italic: dice.roll(3) == 0,
                underline: dice.roll(5) == 0,
                strikethrough: dice.roll(5) == 0,
                ..Marks::default()
            };
            if dice.roll(5) == 0 {
                marks.link = Some(dice.pick(LINKS).to_string());
            }
            if dice.roll(4) == 0 {
                marks.comment = Some(dice.pick(NOTES).to_string());
                marks.comment_kind = NoteKind::ALL[dice.roll(4)];
                marks.comment_resolved = dice.roll(3) == 0;
            }
            if dice.roll(5) == 0 {
                marks.highlight = Some(Highlight::ALL[dice.roll(4)]);
            }
            run(&text, marks)
        })
        .collect()
}

#[test]
fn two_thousand_random_documents_round_trip() {
    let mut dice = Dice(0x5EED);
    for _ in 0..2000 {
        let blocks: Vec<Block> = (0..dice.roll(6))
            .map(|_| {
                let kind = match dice.roll(10) {
                    0 => BlockKind::Heading {
                        level: 1 + dice.roll(6) as u8,
                        inlines: random_inlines(&mut dice),
                    },
                    1 => BlockKind::Quote {
                        inlines: random_inlines(&mut dice),
                    },
                    2 => BlockKind::Code {
                        inlines: random_inlines(&mut dice),
                    },
                    3 => {
                        // Each item at most one level under the one before.
                        let mut depth = 0u8;
                        BlockKind::List {
                            ordered: dice.roll(2) == 0,
                            items: (0..dice.roll(4))
                                .map(|index| {
                                    depth = if index == 0 { 0 } else { dice.roll(usize::from(depth) + 2) as u8 };
                                    let task = match dice.roll(3) {
                                        0 => None,
                                        1 => Some(false),
                                        _ => Some(true),
                                    };
                                    ListItem { id: Id::new(), inlines: random_inlines(&mut dice), depth, task }
                                })
                                .collect(),
                        }
                    }
                    4 => BlockKind::SceneBreak,
                    5 => BlockKind::Image {
                        src: ["../attachments/x.png", "beside.jpg", "../notes/a b.jpg", "pic (2).png"][dice.roll(4)].into(),
                        alt: random_inlines(&mut dice).iter().map(|inline| inline.text.as_str()).collect::<String>().replace('\n', " "),
                    },
                    6 => {
                        let columns = 1 + dice.roll(3);
                        BlockKind::Table {
                            align: (0..dice.roll(4)).map(|_| [Align::None, Align::Left, Align::Center, Align::Right][dice.roll(4)]).collect(),
                            rows: (0..dice.roll(3)).map(|_| (0..columns + dice.roll(2)).map(|_| random_inlines(&mut dice)).collect()).collect(),
                        }
                    }
                    _ => BlockKind::Paragraph {
                        inlines: random_inlines(&mut dice),
                    },
                };
                Block { id: Id::new(), kind }
            })
            .collect();
        assert_round_trip(&blocks);
    }
}

/// What the Markdown page sends while the writer is typing: marks not yet
/// closed, a list item or quote just started, a heading with no space. Each
/// is read without losing a character, and reads the same once written
/// back, so a scene left like this opens again as it was left.
#[test]
fn text_half_typed_on_the_page_reads_back_stably() {
    // Each with the letters and digits it should keep: a list's numbers
    // are its marker, not text.
    for (typed, wanted) in [
        ("It was **dar", "Itwasdar"),
        ("It was *dark", "Itwasdark"),
        ("==bright", "bright"),
        ("{==bright==}{>>why", "brightwhy"),
        ("[the harbor](", "theharbor"),
        ("#Heading with no space", "Headingwithnospace"),
        ("- ", ""),
        ("- one
- ", "one"),
        ("1. one
2. ", "one"),
        ("> ", ""),
        ("> She said
>", "Shesaid"),
        ("```
let x", "letx"),
        ("* * ", ""),
        ("trailing space ", "trailingspace"),
    ] {
        let read = markdown_to_blocks(typed);
        let written = blocks_to_markdown(&read);
        let again = markdown_to_blocks(&written);
        assert!(same_content(&read, &again), "{typed:?} read again differs:\n{written}");
        assert_eq!(blocks_to_markdown(&again), written, "{typed:?} is not stable");
        // Nothing the writer typed is gone, except the marks that made a
        // block and the spaces Markdown trims.
        let text: String = Document { blocks: read, ..Document::new(Id::new()) }.to_plain_text();
        let kept: String = text.chars().filter(|c| c.is_alphanumeric()).collect();
        assert_eq!(kept, wanted, "{typed:?} lost text");
    }
}

/// `==text==`, as other Markdown editors write a highlight, reads as a
/// yellow one; written back, it is `{==text==}`, which reads the same.
#[test]
fn double_equals_is_a_yellow_highlight() {
    let blocks = markdown_to_blocks("A ==bright== day, a == b, and ==open");
    let BlockKind::Paragraph { inlines } = &blocks[0].kind else {
        panic!("a paragraph");
    };
    let lit: Vec<(&str, Option<Highlight>)> = inlines.iter().map(|inline| (inline.text.as_str(), inline.marks.highlight)).collect();
    assert_eq!(
        lit,
        vec![("A ", None), ("bright", Some(Highlight::Yellow)), (" day, a == b, and ==open", None)]
    );
    assert_eq!(blocks_to_markdown(&blocks), "A {==bright==} day, a \\=\\= b, and \\=\\=open\n");
}

/// A footnote becomes a note on the word before its mark, and its line
/// goes. One with no text, or no word before it, stays as written.
#[test]
fn footnotes_are_read_as_notes_on_the_word_before_them() {
    let text = concat!(
        "The ship sailed[^1] at dawn, *slowly*[^tide].\n",
        "\n",
        "Code `x[^1]` and [^1] alone and a gap[^9].\n",
        "\n",
        "[^1]: Which ship? {Check}\n",
        "[^tide]: The tide was out.\n",
    );
    let blocks = markdown_to_blocks(text);
    assert_eq!(blocks.len(), 2, "the footnote lines are gone: {blocks:#?}");
    let BlockKind::Paragraph { inlines } = &blocks[0].kind else {
        panic!("a paragraph");
    };
    let noted: Vec<(&str, Option<&str>, bool)> = inlines
        .iter()
        .map(|inline| (inline.text.as_str(), inline.marks.comment.as_deref(), inline.marks.italic))
        .collect();
    assert_eq!(
        noted,
        vec![
            ("The ship ", None, false),
            ("sailed", Some("Which ship? {Check}"), false),
            (" at dawn, ", None, false),
            ("slowly", Some("The tide was out."), true),
            (".", None, false),
        ]
    );
    let BlockKind::Paragraph { inlines } = &blocks[1].kind else {
        panic!("a paragraph");
    };
    let text: String = inlines.iter().map(|inline| inline.text.as_str()).collect();
    // The reader has no inline code, so the backticks are text; the mark
    // inside them is still not taken for a footnote.
    assert_eq!(text, "Code `x[^1]` and [^1] alone and a gap[^9].");
    // Written back as notes, they read the same.
    let written = blocks_to_markdown(&blocks);
    assert!(same_content(&blocks, &markdown_to_blocks(&written)), "{written}");
}

/// `_italic_` and `__bold__`, as another editor or a person writes them,
/// read as `*` and `**` do; underscores inside a word are text.
#[test]
fn underscores_are_emphasis_except_inside_a_word() {
    let blocks = markdown_to_blocks("A _soft_ and __loud__ snake_case_name.");
    let BlockKind::Paragraph { inlines } = &blocks[0].kind else {
        panic!("a paragraph");
    };
    let read: Vec<(&str, bool, bool)> = inlines.iter().map(|inline| (inline.text.as_str(), inline.marks.italic, inline.marks.bold)).collect();
    assert_eq!(
        read,
        vec![
            ("A ", false, false),
            ("soft", true, false),
            (" and ", false, false),
            ("loud", false, true),
            (" snake_case_name.", false, false),
        ]
    );
}

/// A list nested in a file from elsewhere is read with its levels, a
/// sublist with another marker among them, and written back nested under
/// the text of the item above, in the list's own markers.
#[test]
fn nested_lists_are_read_with_their_levels() {
    let levels = |markdown: &str| -> Vec<(bool, Vec<(u8, String)>)> {
        markdown_to_blocks(markdown)
            .iter()
            .filter_map(|block| match &block.kind {
                BlockKind::List { ordered, items } => Some((
                    *ordered,
                    items.iter().map(|item| (item.depth, item.inlines.iter().map(|inline| inline.text.as_str()).collect())).collect(),
                )),
                _ => None,
            })
            .collect()
    };
    let level = |depth: u8, text: &str| (depth, text.to_string());
    assert_eq!(levels("- a\n  - b\n    - c\n- d\n"), [(false, vec![level(0, "a"), level(1, "b"), level(2, "c"), level(0, "d")])]);
    assert_eq!(levels("1. a\n   - b\n2. c\n"), [(true, vec![level(0, "a"), level(1, "b"), level(0, "c")])], "a sublist of another kind stays in its list");
    assert_eq!(levels("10. ten\n    1. sub\n"), [(true, vec![level(0, "ten"), level(1, "sub")])]);
    assert_eq!(levels("- a\n      - far in\n"), [(false, vec![level(0, "a"), level(1, "far in")])], "never more than one level under the item above");
    assert_eq!(levels("- a\n  carried on\n"), [(false, vec![level(0, "a carried on")])], "an indented line that is not an item carries the item on, as a soft break");

    let written = blocks_to_markdown(&markdown_to_blocks("1. a\n   - b\n2. c\n"));
    assert_eq!(written, "1. a\n   1. b\n2. c\n");
    let written = blocks_to_markdown(&markdown_to_blocks("- a\n  - b\n    - c\n"));
    assert_eq!(written, "- a\n  - b\n    - c\n");
}

/// A task is an item with `[ ]` or `[x]` after its marker, as GitHub and
/// Obsidian write them: open, done (in either case of x), or not a task.
#[test]
fn task_items_are_read_open_or_done() {
    let tasks = |markdown: &str| -> Vec<(Option<bool>, String)> {
        markdown_to_blocks(markdown)
            .iter()
            .flat_map(|block| match &block.kind {
                BlockKind::List { items, .. } => items.clone(),
                _ => Vec::new(),
            })
            .map(|item| (item.task, item.inlines.iter().map(|inline| inline.text.as_str()).collect()))
            .collect()
    };
    let task = |state: Option<bool>, text: &str| (state, text.to_string());
    assert_eq!(
        tasks("- [ ] buy rope\n- [x] mend the net\n- [X] row out\n- plain\n- [ ]\n"),
        [task(Some(false), "buy rope"), task(Some(true), "mend the net"), task(Some(true), "row out"), task(None, "plain"), task(Some(false), "")]
    );
    assert_eq!(tasks("1. [ ] first\n"), [task(Some(false), "first")]);
    assert_eq!(tasks("- [?] not one\n"), [task(None, "[?] not one")], "only a space or an x makes a task");
    assert_eq!(blocks_to_markdown(&markdown_to_blocks("- [ ] a\n  - [X] b\n")), "- [ ] a\n  - [x] b\n");
}

/// A line that holds only `![words](path)` is a picture, when its path,
/// relative to its file one folder down, stays in the project: one `../`
/// reaches the project folder. A picture from the web, one outside the project,
/// or one in the middle of a sentence stays text, every character kept.
#[test]
fn a_picture_on_its_own_line_inside_the_project_is_an_image() {
    let kinds = |markdown: &str| -> Vec<String> {
        markdown_to_blocks(markdown)
            .iter()
            .map(|block| match &block.kind {
                BlockKind::Image { src, alt } => format!("image {src} | {alt}"),
                BlockKind::Paragraph { inlines } => format!("text {}", inlines.iter().map(|inline| inline.text.as_str()).collect::<String>()),
                other => format!("{other:?}"),
            })
            .collect()
    };
    assert_eq!(kinds("![The quay](attachments/n1/quay.png)\n"), ["image attachments/n1/quay.png | The quay"]);
    assert_eq!(kinds("![](<attachments/my pic.png>)\n"), ["image attachments/my pic.png | "], "a path in angle brackets");
    assert!(kinds("![Gulls](https://example.com/gulls.png)\n")[0].starts_with("text "), "a picture from the web");
    assert_eq!(kinds("![Up](../attachments/up.png)\n"), ["image ../attachments/up.png | Up"], "one step up is the project folder");
    assert!(kinds("![Out](../../outside.png)\n")[0].starts_with("text "), "out of the project");
    assert!(kinds("![Back](../a/../../b.png)\n")[0].starts_with("text "), "nor out by the way back");
    assert!(kinds("![Root](/etc/x.png)\n")[0].starts_with("text "), "from the root");
    assert!(kinds("See ![quay](attachments/q.png) here\n")[0].starts_with("text "), "inside a sentence");
    assert_eq!(blocks_to_markdown(&markdown_to_blocks("![The quay](attachments/n1/quay.png)\n")), "![The quay](attachments/n1/quay.png)\n");
}

fn table(align: Vec<Align>, rows: Vec<Vec<Vec<Inline>>>) -> Block {
    Block { id: Id::new(), kind: BlockKind::Table { align, rows } }
}

fn cell(text: &str) -> Vec<Inline> {
    if text.is_empty() {
        Vec::new()
    } else {
        vec![Inline::text(text)]
    }
}

/// The cells of the tables read from `markdown`, as text, and what else
/// was read, by kind.
fn tables(markdown: &str) -> Vec<String> {
    markdown_to_blocks(markdown)
        .iter()
        .map(|block| match &block.kind {
            BlockKind::Table { align, rows } => format!(
                "table {align:?} {}",
                rows.iter()
                    .map(|row| row.iter().map(|cell| cell.iter().map(|inline| inline.text.as_str()).collect::<String>()).collect::<Vec<_>>().join(","))
                    .collect::<Vec<_>>()
                    .join(" / ")
            ),
            BlockKind::Paragraph { inlines } => format!("text {}", inlines.iter().map(|inline| inline.text.as_str()).collect::<String>()),
            other => format!("{other:?}"),
        })
        .collect()
}

/// A table is written as GitHub writes one, its columns padded to line up,
/// and read back the same: its alignments, a pipe in a cell, a link to a
/// note with other words, a line break, and an empty cell.
#[test]
fn a_table_is_written_as_github_markdown_and_read_back() {
    let link = Marks { link: Some("https://example.com".into()), ..Marks::default() };
    let blocks = vec![
        paragraph(vec![run("Before.", Marks::default())]),
        table(
            vec![Align::None, Align::Left, Align::Center, Align::Right],
            vec![
                vec![cell("Who"), cell("Where"), cell("When"), cell("Tide")],
                vec![vec![run("Mara", bold())], cell("the [[Quay|north quay]]"), cell("dawn\nand dusk"), cell("3 | 4")],
                vec![cell(""), vec![run("site", link)], cell("noon"), cell("")],
            ],
        ),
        paragraph(vec![run("After.", Marks::default())]),
    ];
    let text = assert_round_trip(&blocks);
    assert_eq!(
        text,
        concat!(
            "Before.\n\n",
            "| Who      | Where                       | When             | Tide   |\n",
            "| -------- | :-------------------------- | :--------------: | -----: |\n",
            "| **Mara** | the [[Quay\\|north quay]]    | dawn<br>and dusk | 3 \\| 4 |\n",
            "|          | [site](https://example.com) | noon             |        |\n",
            "\nAfter.\n",
        )
    );
}

/// Rows typed by hand with too few or too many cells are filled out or cut
/// to the header's width, as GitHub shows them; the pipes at the ends of a
/// row may be left off, and spaces round a cell are not its text. A line
/// with no pipe is a row of one cell, and a table may follow a paragraph's
/// line, as GitHub and the page read them.
#[test]
fn a_table_typed_by_hand_is_read_as_github_reads_it() {
    assert_eq!(
        tables("Name | Age\n:--- | ---:\nMara|30|extra\n| Tobin |\n"),
        ["table [Left, Right] Name,Age / Mara,30 / Tobin,"]
    );
    assert_eq!(tables("| Only |\n| --- |\n"), ["table [None] Only"], "a header alone");
    assert_eq!(tables("| a | b |\n| --- | --- |\n| 1 | 2 |\n\nAfter.\n")[1], "text After.", "a blank line ends it");
    assert_eq!(tables("| a | b |\n| --- | --- |\n| 1 | 2 |\nno pipe\n"), ["table [None, None] a,b / 1,2 / no pipe,"], "a line with no pipe");
    assert_eq!(tables("| a |\n| --- |\n# Next\n").len(), 2, "another block ends it");
    assert_eq!(tables("Text.\n| a | b |\n| --- | --- |\n"), ["text Text.", "table [None, None] a,b"], "after a paragraph's line");
}

/// Lines with pipes are a table only with a row of dashes under the first,
/// with as many cells; a paragraph's text is never read as one.
#[test]
fn only_a_header_and_its_dashes_make_a_table() {
    assert_eq!(tables("a | b\nc | d\n"), ["text a | b c | d"], "no dashes row");
    assert_eq!(tables("| a | b |\n| --- |\n"), ["text | a | b | | --- |"], "a dashes row of another width");
    let prose = vec![paragraph(vec![run("x | y\n:- | -:", Marks::default())])];
    let text = assert_round_trip(&prose);
    assert!(text.contains("x \\| y"), "a pipe in text is escaped: {text}");
}

/// A table with no rows is no table, and its rows are as wide as its
/// header, in canonical form.
#[test]
fn a_table_in_canonical_form_is_as_wide_as_its_header() {
    let blocks = canonical_blocks(&[
        table(vec![], vec![]),
        table(vec![Align::Right], vec![vec![cell("a"), cell("b")], vec![cell("1")], vec![cell("1"), cell("2"), cell("3")]]),
    ]);
    assert_eq!(blocks.len(), 1);
    let BlockKind::Table { align, rows } = &blocks[0].kind else { panic!("expected a table") };
    assert_eq!(align, &[Align::Right, Align::None]);
    assert!(rows.iter().all(|row| row.len() == 2));
}

/// A table in HTML: written with its header and alignments, and read back,
/// as a table copied from a web page or a word processor is pasted.
#[test]
fn a_table_is_written_and_read_as_html() {
    let mut document = Document::new(Id::new());
    document.blocks = vec![table(vec![Align::None, Align::Right], vec![vec![cell("Who"), cell("Age")], vec![vec![run("Mara", bold())], cell("30")]])];
    let html = document.to_html();
    assert_eq!(
        html,
        concat!(
            "<table><thead><tr><th>Who</th><th style=\"text-align:right\">Age</th></tr></thead>",
            "<tbody><tr><td><strong>Mara</strong></td><td style=\"text-align:right\">30</td></tr></tbody></table>",
        )
    );
    let mut read = Document::new(Id::new());
    read.replace_html(&html);
    assert!(same_content(&canonical_blocks(&document.blocks), &canonical_blocks(&read.blocks)), "{:#?}", read.blocks);
    read.replace_html("<p>Before</p><table><tr><td align=\"center\"><p>a</p></td><td>b</td></tr><tr><td>c</td></tr></table>");
    assert_eq!(markdown_to_blocks(&blocks_to_markdown(&read.blocks)).len(), 2);
    assert_eq!(blocks_to_markdown(&read.blocks), "Before\n\n| a   | b   |\n| :-: | --- |\n| c   |     |\n");
}

/// The reader remembers where it last found the end of a link, a note, or
/// a highlight, so that a long paragraph of brackets is read once. What it
/// reads must not change: a link, a note, and a highlight after many
/// brackets, escaped or not, are found as before.
#[test]
fn a_paragraph_of_many_brackets_reads_as_before() {
    let text = "[web](https://x.org) and \\[not](a link) and {==seen==}{>>Question: why?<<} \
                and ==bright== and [last](<a b>) then [[A]] and [[B|b]] and [[C]] end.";
    let blocks = markdown_to_blocks(text);
    assert_eq!(blocks.len(), 1);
    let BlockKind::Paragraph { inlines } = &blocks[0].kind else {
        panic!("expected a paragraph");
    };
    let all: String = inlines.iter().map(|inline| inline.text.as_str()).collect();
    assert_eq!(
        all,
        "web and [not](a link) and seen and bright and last then [[A]] and [[B|b]] and [[C]] end."
    );
    let with = |text: &str| inlines.iter().find(|inline| inline.text == text).unwrap_or_else(|| panic!("{text} in {inlines:?}"));
    assert_eq!(with("web").marks.link.as_deref(), Some("https://x.org"));
    assert_eq!(with("last").marks.link.as_deref(), Some("a b"));
    assert_eq!(with("bright").marks.highlight, Some(Highlight::Yellow));
    let seen = with("seen");
    assert_eq!((seen.marks.note(), seen.marks.comment_kind), (Some("why?"), NoteKind::Question));
    assert!(inlines.iter().filter(|inline| inline.text.contains("[[")).all(|inline| inline.marks.link.is_none()));
}

/// A `[[link]]` to a note is text: its bracket does not open a web link
/// that comes later in the paragraph, so a paragraph with both reads back
/// as it was written.
#[test]
fn a_note_link_before_a_web_link_reads_back() {
    let link = Marks { link: Some("https://x.org".into()), ..Marks::default() };
    let blocks = vec![paragraph(vec![
        run("[[A]] and [[B|b]] then ", Marks::default()),
        run("web", link.clone()),
        run(" and [[C]] then ", Marks::default()),
        run("[[D]] here", link),
        run(" end.", Marks::default()),
    ])];
    let written = assert_round_trip(&blocks);
    assert_eq!(written.trim_end(), "[[A]] and [[B|b]] then [web](https://x.org) and [[C]] then [[[D]] here](https://x.org) end.");
}
