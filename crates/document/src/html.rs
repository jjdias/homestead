//! Restricted HTML used by the desktop editor.
//!
//! This is an interchange format for the structured document model, not a
//! general HTML engine. Unknown tags are ignored; script never round-trips.

use homestead_core::Id;

use crate::model::{
    normalize_link, project_path, Align, Block, BlockKind, Document, Highlight, Inline, ListItem, Marks, NoteKind,
};

/// A table's row: its cells, each a run of inlines.
type Row = Vec<Vec<Inline>>;

impl Document {
    pub fn to_html(&self) -> String {
        self.blocks.iter().map(|block| block_to_html(block, &mut None)).collect()
    }

    /// The text as a reader of the compiled book sees it, written and
    /// escaped as `to_html` writes it: highlights and resolved notes are
    /// left out, and at the end of each open note `note` is given the note's
    /// text (with its kind in front, as compile writes it) and returns the
    /// HTML to put there, such as a footnote mark. What `note` returns is
    /// written as it is, so it must escape what it takes from the note.
    pub fn to_reader_html(&self, note: &mut dyn FnMut(&str) -> String) -> String {
        let mut reader = self.clone();
        reader.edit_marks(|marks| {
            marks.highlight = None;
            marks.comment = marks.reader_note();
            marks.footnote = None;
            marks.comment_kind = NoteKind::Comment;
            marks.comment_resolved = false;
        });
        let mut note = Some(note);
        reader.blocks.iter().map(|block| block_to_html(block, &mut note)).collect()
    }
}

/// Text escaped for HTML, in an element or in a quoted attribute.
pub fn escape_html(text: &str) -> String {
    escape_attr(text)
}

/// Where the reader's HTML puts an open note: `None` writes the note into
/// the text, as the editor needs it.
type NoteWriter<'a> = Option<&'a mut dyn FnMut(&str) -> String>;

impl Document {

    pub fn replace_html(&mut self, html: &str) {
        let parsed = parse_html(html);
        self.blocks = reuse_ids(&self.blocks, parsed);
        self.updated_at = homestead_core::Timestamp::now();
    }

    /// Take these blocks as the text, as `replace_html` takes the page's
    /// HTML: a block keeps the id of the one it replaces, at the same place,
    /// so tracked changes and links to a block still find it.
    pub fn replace_blocks(&mut self, blocks: Vec<Block>) {
        self.blocks = reuse_ids(&self.blocks, blocks);
        self.updated_at = homestead_core::Timestamp::now();
    }
}

fn block_to_html(block: &Block, notes: &mut NoteWriter<'_>) -> String {
    match &block.kind {
        BlockKind::Paragraph { inlines } => format!("<p>{}</p>", inlines_to_html(inlines, true, notes)),
        BlockKind::Heading { level, inlines } => {
            let level = (*level).clamp(1, 6);
            format!("<h{level}>{}</h{level}>", inlines_to_html(inlines, true, notes))
        }
        BlockKind::Quote { inlines } => {
            format!("<blockquote>{}</blockquote>", inlines_to_html(inlines, true, notes))
        }
        BlockKind::List { ordered, items } => {
            // A nested item's list is inside the item above it.
            let tag = if *ordered { "ol" } else { "ul" };
            let mut out = format!("<{tag}>");
            let mut depth = 0u8;
            for (index, item) in items.iter().enumerate() {
                let here = if index == 0 { 0 } else { item.depth.min(depth.saturating_add(1)) };
                if index > 0 {
                    if here > depth {
                        out.push_str(&format!("<{tag}>"));
                    } else {
                        out.push_str("</li>");
                        for _ in here..depth {
                            out.push_str(&format!("</{tag}></li>"));
                        }
                    }
                }
                // A task is marked on its item; the page's stylesheet draws
                // its box, so its text stays its own.
                let open = match item.task {
                    Some(true) => "<li data-task=\"done\">",
                    Some(false) => "<li data-task=\"open\">",
                    None => "<li>",
                };
                out.push_str(&format!("{open}{}", inlines_to_html(&item.inlines, true, notes)));
                depth = here;
            }
            out.push_str("</li>");
            for _ in 0..depth {
                out.push_str(&format!("</{tag}></li>"));
            }
            out.push_str(&format!("</{tag}>"));
            out
        }
        BlockKind::Code { inlines } => format!("<pre>{}</pre>", inlines_to_html(inlines, false, notes)),
        BlockKind::SceneBreak => "<hr>".into(),
        // Closed, so that it is well-formed in an ebook's pages too.
        BlockKind::Image { src, alt } => format!("<img src=\"{}\" alt=\"{}\"/>", escape_html(src), escape_html(alt)),
        BlockKind::Table { align, rows } => {
            // The first row is the header; each cell says how its column
            // is aligned.
            let mut row_html = |row: &[Vec<Inline>], tag: &str| -> String {
                let cells: String = row
                    .iter()
                    .enumerate()
                    .map(|(at, cell)| {
                        let style = match align.get(at).copied().unwrap_or_default() {
                            Align::None => "",
                            Align::Left => " style=\"text-align:left\"",
                            Align::Center => " style=\"text-align:center\"",
                            Align::Right => " style=\"text-align:right\"",
                        };
                        format!("<{tag}{style}>{}</{tag}>", inlines_to_html(cell, true, notes))
                    })
                    .collect();
                format!("<tr>{cells}</tr>")
            };
            let mut out = String::from("<table>");
            if let Some((head, body)) = rows.split_first() {
                out.push_str(&format!("<thead>{}</thead>", row_html(head, "th")));
                if !body.is_empty() {
                    let body: String = body.iter().map(|row| row_html(row, "td")).collect();
                    out.push_str(&format!("<tbody>{body}</tbody>"));
                }
            }
            out.push_str("</table>");
            out
        }
    }
}

/// `breaks` writes a line break as `<br>`, as a browser shows one outside
/// code. A browser also shows nothing for an empty block, and hides a final
/// `<br>`, so one more is added for an empty block or one ending in a break.
fn inlines_to_html(inlines: &[Inline], breaks: bool, notes: &mut NoteWriter<'_>) -> String {
    let mut out = String::new();
    for (at, inline) in inlines.iter().enumerate() {
        let Some(write_note) = notes.as_mut() else {
            out.push_str(&inline_to_html(inline, breaks));
            continue;
        };
        let note = inline.marks.comment.as_deref();
        let mut plain = inline.clone();
        plain.marks.comment = None;
        out.push_str(&inline_to_html(&plain, breaks));
        // A note over several runs is marked once, after the last of them.
        let ends_note = inlines.get(at + 1).map(|next| next.marks.comment.as_deref()) != Some(note);
        if let Some(note) = note.filter(|_| ends_note) {
            out.push_str(&write_note(note));
        }
    }
    let text: String = inlines.iter().map(|inline| inline.text.as_str()).collect();
    if breaks && (text.is_empty() || text.ends_with('\n')) {
        out.push_str("<br>");
    }
    out
}

fn inline_to_html(inline: &Inline, breaks: bool) -> String {
    let mut body = escape_text(&inline.text);
    if body.is_empty() {
        return body;
    }
    if breaks {
        body = body.replace('\n', "<br>");
    }
    if inline.marks.strikethrough {
        body = format!("<s>{body}</s>");
    }
    if inline.marks.underline {
        body = format!("<u>{body}</u>");
    }
    if inline.marks.italic {
        body = format!("<em>{body}</em>");
    }
    if inline.marks.bold {
        body = format!("<strong>{body}</strong>");
    }
    if let Some(url) = inline.marks.link.as_deref().and_then(normalize_link) {
        body = format!("<a href=\"{}\">{body}</a>", escape_attr(&url));
    }
    if let Some(color) = inline.marks.highlight {
        let color = color.as_str();
        body = format!("<mark class=\"ws-hl\" data-highlight=\"{color}\">{body}</mark>");
    }
    if let Some(note) = inline.marks.note() {
        let attr = escape_attr(note);
        let kind = inline.marks.comment_kind;
        let mut extra = String::new();
        let mut title = attr.clone();
        if kind != NoteKind::Comment {
            extra.push_str(&format!(" data-kind=\"{}\"", kind.as_str()));
            title = format!("{}: {title}", kind.label());
        }
        if inline.marks.comment_resolved {
            extra.push_str(" data-resolved=\"true\"");
            title.push_str(" (resolved)");
        }
        body = format!(
            "<span class=\"ws-comment\" data-comment=\"{attr}\"{extra} title=\"{title}\">{body}</span>"
        );
    }
    body
}

fn escape_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_attr(text: &str) -> String {
    escape_text(text).replace('"', "&quot;")
}

fn parse_html(html: &str) -> Vec<Block> {
    let tokens = tokenize(html);
    let mut blocks = Vec::new();
    let mut marks = Marks::default();
    let mut comment_stack: Vec<(Option<String>, NoteKind, bool)> = Vec::new();
    let mut highlight_stack: Vec<Option<Highlight>> = Vec::new();
    let mut current_inlines: Vec<Inline> = Vec::new();
    let mut list_items: Vec<ListItem> = Vec::new();
    let mut list_ordered = false;
    let mut in_list = false;
    // Lists open inside lists, and for each open item whether it was
    // already taken, when a list nested in it began.
    let mut list_depth: u8 = 0;
    let mut open_items: Vec<bool> = Vec::new();
    // Each open item's task: from `data-task`, or from a checkbox in it, as
    // GitHub and other pages write one.
    let mut item_tasks: Vec<Option<bool>> = Vec::new();
    let mut block_tag: Option<OpenBlock> = None;
    // A table's rows of cells, while one is read, how its columns are
    // aligned, from its first row, and whether a cell is open.
    let mut table: Option<(Vec<Align>, Vec<Row>)> = None;
    let mut in_cell = false;
    // The last thing read was a `<br>`; at the end of a block it is the
    // browser's placeholder, not a break the writer typed.
    let mut last_br = false;

    for token in tokens {
        match token {
            Token::Text(text) => {
                let text = unescape(&text);
                if text.is_empty() {
                    continue;
                }
                last_br = false;
                push_text(&mut current_inlines, &text, &marks);
            }
            Token::Start(tag, attrs) => match tag.as_str() {
                "p" | "div" => {
                    if !in_list && !in_cell {
                        flush_named_block(&mut blocks, &mut current_inlines, block_tag, &mut last_br);
                        block_tag = Some(OpenBlock::Paragraph);
                    }
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    flush_named_block(&mut blocks, &mut current_inlines, block_tag, &mut last_br);
                    let level = tag.as_bytes()[1].saturating_sub(b'0');
                    block_tag = Some(OpenBlock::Heading(level.clamp(1, 6)));
                }
                "blockquote" => {
                    flush_named_block(&mut blocks, &mut current_inlines, block_tag, &mut last_br);
                    block_tag = Some(OpenBlock::Quote);
                }
                "pre" => {
                    close_list(&mut blocks, &mut list_items, list_ordered, &mut in_list);
                    flush_named_block(&mut blocks, &mut current_inlines, block_tag, &mut last_br);
                    block_tag = Some(OpenBlock::Code);
                }
                "ul" | "ol" if in_list => {
                    // A list nested in an item: the item's own text first.
                    if let Some(taken) = open_items.last_mut().filter(|taken| !**taken) {
                        *taken = true;
                        drop_placeholder(&mut current_inlines, &mut last_br);
                        let task = item_tasks.last().copied().flatten();
                        list_items.push(ListItem { id: Id::new(), inlines: take_inlines(&mut current_inlines), depth: list_depth.saturating_sub(1), task });
                    }
                    list_depth = list_depth.saturating_add(1);
                }
                "ul" | "ol" => {
                    flush_named_block(&mut blocks, &mut current_inlines, block_tag, &mut last_br);
                    in_list = true;
                    list_ordered = tag == "ol";
                    list_items.clear();
                    list_depth = 1;
                    open_items.clear();
                    item_tasks.clear();
                    block_tag = None;
                }
                "li" => {
                    current_inlines.clear();
                    open_items.push(false);
                    item_tasks.push(match attr(&attrs, "data-task") {
                        Some("done") => Some(true),
                        Some("open") => Some(false),
                        _ => None,
                    });
                }
                "input" if attr(&attrs, "type").is_some_and(|kind| kind.eq_ignore_ascii_case("checkbox")) => {
                    if let Some(task) = item_tasks.last_mut() {
                        *task = Some(attr(&attrs, "checked").is_some());
                    }
                }
                // A picture whose path stays in the project; one from the web
                // is left out, as it is no picture of this project.
                "img" => {
                    if let Some(src) = attr(&attrs, "src").map(unescape).and_then(|src| project_path(&src)) {
                        close_list(&mut blocks, &mut list_items, list_ordered, &mut in_list);
                        flush_named_block(&mut blocks, &mut current_inlines, block_tag, &mut last_br);
                        block_tag = None;
                        let alt = attr(&attrs, "alt").map(unescape).unwrap_or_default();
                        blocks.push(Block { id: Id::new(), kind: BlockKind::Image { src, alt } });
                    }
                }
                "table" if table.is_none() => {
                    close_list(&mut blocks, &mut list_items, list_ordered, &mut in_list);
                    flush_named_block(&mut blocks, &mut current_inlines, block_tag, &mut last_br);
                    block_tag = None;
                    table = Some((Vec::new(), Vec::new()));
                }
                "tr" => {
                    if let Some((_, rows)) = table.as_mut() {
                        rows.push(Vec::new());
                    }
                }
                "td" | "th" => {
                    if let Some((align, rows)) = table.as_mut() {
                        current_inlines.clear();
                        last_br = false;
                        in_cell = true;
                        if rows.len() <= 1 {
                            let style = attr(&attrs, "style").unwrap_or("").replace(' ', "").to_ascii_lowercase();
                            let side = attr(&attrs, "align").map(str::to_ascii_lowercase);
                            let says = |name: &str| style.contains(&format!("text-align:{name}")) || side.as_deref() == Some(name);
                            align.push(if says("left") {
                                Align::Left
                            } else if says("center") {
                                Align::Center
                            } else if says("right") {
                                Align::Right
                            } else {
                                Align::None
                            });
                        }
                    }
                }
                "hr" => {
                    close_list(&mut blocks, &mut list_items, list_ordered, &mut in_list);
                    flush_named_block(&mut blocks, &mut current_inlines, block_tag, &mut last_br);
                    block_tag = None;
                    blocks.push(Block {
                        id: Id::new(),
                        kind: BlockKind::SceneBreak,
                    });
                }
                "br" => {
                    push_text(&mut current_inlines, "\n", &marks);
                    last_br = true;
                }
                "strong" | "b" => marks.bold = true,
                "em" | "i" => marks.italic = true,
                "u" => marks.underline = true,
                "s" | "strike" | "del" => marks.strikethrough = true,
                "a" => {
                    marks.link = attrs
                        .iter()
                        .find(|(name, _)| name == "href")
                        .and_then(|(_, value)| normalize_link(&unescape(value)));
                }
                "span" => {
                    comment_stack.push((
                        marks.comment.clone(),
                        marks.comment_kind,
                        marks.comment_resolved,
                    ));
                    if let Some(note) = attr(&attrs, "data-comment")
                        .map(|value| unescape(value).trim().to_string())
                        .filter(|note| !note.is_empty())
                    {
                        marks.comment = Some(note);
                        marks.comment_kind = attr(&attrs, "data-kind")
                            .and_then(NoteKind::from_id)
                            .unwrap_or_default();
                        marks.comment_resolved = attr(&attrs, "data-resolved") == Some("true");
                    }
                }
                "mark" => {
                    highlight_stack.push(marks.highlight);
                    if let Some(color) = attr(&attrs, "data-highlight").and_then(Highlight::from_id)
                    {
                        marks.highlight = Some(color);
                    }
                }
                _ => {}
            },
            Token::End(tag) => match tag.as_str() {
                "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" | "pre" => {
                    if !((in_list || in_cell) && matches!(tag.as_str(), "p" | "div")) {
                        flush_named_block(&mut blocks, &mut current_inlines, block_tag, &mut last_br);
                        block_tag = None;
                    }
                }
                "td" | "th" if in_cell => {
                    in_cell = false;
                    drop_placeholder(&mut current_inlines, &mut last_br);
                    if let Some((_, rows)) = table.as_mut() {
                        if rows.is_empty() {
                            rows.push(Vec::new());
                        }
                        if let Some(row) = rows.last_mut() {
                            row.push(std::mem::take(&mut current_inlines));
                        }
                    }
                }
                "table" => {
                    // Each row as wide as the first.
                    if let Some((mut align, rows)) = table.take() {
                        let rows: Vec<Vec<Vec<Inline>>> = rows.into_iter().filter(|row| !row.is_empty()).collect();
                        if let Some(columns) = rows.first().map(Vec::len) {
                            align.resize(columns, Align::None);
                            let rows = rows
                                .into_iter()
                                .map(|mut row| {
                                    row.resize(columns, Vec::new());
                                    row
                                })
                                .collect();
                            blocks.push(Block { id: Id::new(), kind: BlockKind::Table { align, rows } });
                        }
                    }
                }
                "li" => {
                    // An item whose text was taken when its nested list began
                    // has nothing more to give.
                    let task = item_tasks.pop().flatten();
                    if !open_items.pop().unwrap_or(false) {
                        list_items.push(ListItem {
                            id: Id::new(),
                            inlines: {
                                drop_placeholder(&mut current_inlines, &mut last_br);
                                take_inlines(&mut current_inlines)
                            },
                            depth: list_depth.saturating_sub(1),
                            task,
                        });
                    }
                }
                "ul" | "ol" if list_depth > 1 => {
                    list_depth -= 1;
                }
                "ul" | "ol" => {
                    list_depth = 0;
                    if !list_items.is_empty() {
                        blocks.push(Block {
                            id: Id::new(),
                            kind: BlockKind::List {
                                ordered: list_ordered,
                                items: std::mem::take(&mut list_items),
                            },
                        });
                    }
                    in_list = false;
                }
                "strong" | "b" => marks.bold = false,
                "em" | "i" => marks.italic = false,
                "u" => marks.underline = false,
                "s" | "strike" | "del" => marks.strikethrough = false,
                "a" => marks.link = None,
                "span" => {
                    let (comment, kind, resolved) = comment_stack.pop().unwrap_or_default();
                    marks.comment = comment;
                    marks.comment_kind = kind;
                    marks.comment_resolved = resolved;
                }
                "mark" => marks.highlight = highlight_stack.pop().flatten(),
                _ => {}
            },
        }
    }
    flush_named_block(&mut blocks, &mut current_inlines, block_tag, &mut last_br);
    if blocks.is_empty() {
        blocks.push(Block::paragraph(""));
    }
    blocks
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

#[derive(Clone, Copy)]
enum OpenBlock {
    Paragraph,
    Heading(u8),
    Quote,
    Code,
}

fn close_list(
    blocks: &mut Vec<Block>,
    list_items: &mut Vec<ListItem>,
    list_ordered: bool,
    in_list: &mut bool,
) {
    if !*in_list {
        return;
    }
    if !list_items.is_empty() {
        blocks.push(Block {
            id: Id::new(),
            kind: BlockKind::List {
                ordered: list_ordered,
                items: std::mem::take(list_items),
            },
        });
    }
    *in_list = false;
}

/// Take off the `<br>` a browser puts at the end of an empty block, or after
/// a break that ends a block.
fn drop_placeholder(inlines: &mut [Inline], last_br: &mut bool) {
    if std::mem::take(last_br) {
        if let Some(last) = inlines.last_mut() {
            if last.text.ends_with('\n') {
                last.text.pop();
            }
        }
    }
}

fn flush_named_block(
    blocks: &mut Vec<Block>,
    inlines: &mut Vec<Inline>,
    tag: Option<OpenBlock>,
    last_br: &mut bool,
) {
    drop_placeholder(inlines, last_br);
    if inlines.is_empty() {
        return;
    }
    let inlines = take_inlines(inlines);
    let kind = match tag.unwrap_or(OpenBlock::Paragraph) {
        OpenBlock::Heading(level) => BlockKind::Heading {
            level: level.clamp(1, 6),
            inlines,
        },
        OpenBlock::Quote => BlockKind::Quote { inlines },
        OpenBlock::Code => BlockKind::Code { inlines },
        OpenBlock::Paragraph => BlockKind::Paragraph { inlines },
    };
    blocks.push(Block {
        id: Id::new(),
        kind,
    });
}

fn take_inlines(inlines: &mut Vec<Inline>) -> Vec<Inline> {
    if inlines.is_empty() {
        vec![Inline::text("")]
    } else {
        std::mem::take(inlines)
    }
}

fn push_text(inlines: &mut Vec<Inline>, text: &str, marks: &Marks) {
    if let Some(last) = inlines.last_mut() {
        if last.marks == *marks {
            last.text.push_str(text);
            return;
        }
    }
    inlines.push(Inline {
        id: Id::new(),
        text: text.to_string(),
        marks: marks.clone(),
    });
}

fn reuse_ids(old: &[Block], mut new: Vec<Block>) -> Vec<Block> {
    for (index, block) in new.iter_mut().enumerate() {
        let Some(previous) = old.get(index) else {
            continue;
        };
        block.id = previous.id;
        match (&previous.kind, &mut block.kind) {
            (BlockKind::Paragraph { inlines: old_in }, BlockKind::Paragraph { inlines: new_in })
            | (BlockKind::Quote { inlines: old_in }, BlockKind::Quote { inlines: new_in })
            | (
                BlockKind::Heading { inlines: old_in, .. },
                BlockKind::Heading { inlines: new_in, .. },
            )
            | (BlockKind::Code { inlines: old_in }, BlockKind::Code { inlines: new_in }) => {
                zip_inlines(old_in, new_in)
            }
            (BlockKind::List { items: old_items, .. }, BlockKind::List { items: new_items, .. }) => {
                for (old_item, new_item) in old_items.iter().zip(new_items.iter_mut()) {
                    new_item.id = old_item.id;
                    zip_inlines(&old_item.inlines, &mut new_item.inlines);
                }
            }
            (BlockKind::Table { rows: old_rows, .. }, BlockKind::Table { rows: new_rows, .. }) => {
                for (old_cell, new_cell) in old_rows.iter().flatten().zip(new_rows.iter_mut().flatten()) {
                    zip_inlines(old_cell, new_cell);
                }
            }
            _ => {}
        }
    }
    new
}

fn zip_inlines(old: &[Inline], new: &mut [Inline]) {
    for (old_inline, new_inline) in old.iter().zip(new.iter_mut()) {
        new_inline.id = old_inline.id;
    }
}

#[derive(Debug)]
enum Token {
    Text(String),
    Start(String, Vec<(String, String)>),
    End(String),
}

fn tokenize(html: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = html.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '<' {
            let end = chars[i + 1..]
                .iter()
                .position(|ch| *ch == '>')
                .map(|pos| i + 1 + pos);
            let Some(end) = end else {
                tokens.push(Token::Text(chars[i..].iter().collect()));
                break;
            };
            let inner: String = chars[i + 1..end].iter().collect();
            i = end + 1;
            let inner = inner.trim();
            if inner.starts_with("!--") || inner.starts_with('!') || inner.starts_with('?') {
                continue;
            }
            if let Some(name) = inner.strip_prefix('/') {
                tokens.push(Token::End(name.split_whitespace().next().unwrap_or(name).to_lowercase()));
            } else {
                let self_closing = inner.ends_with('/');
                let cleaned = inner.trim_end_matches('/').trim();
                let (name, attrs) = parse_start_tag(cleaned);
                if name == "br" || self_closing && name == "br" {
                    tokens.push(Token::Start(name, attrs));
                } else if self_closing {
                    tokens.push(Token::Start(name.clone(), attrs));
                    tokens.push(Token::End(name));
                } else {
                    tokens.push(Token::Start(name, attrs));
                }
            }
        } else {
            let start = i;
            while i < chars.len() && chars[i] != '<' {
                i += 1;
            }
            tokens.push(Token::Text(chars[start..i].iter().collect()));
        }
    }
    tokens
}

fn parse_start_tag(tag: &str) -> (String, Vec<(String, String)>) {
    let mut parts = tag.split_whitespace();
    let name = parts.next().unwrap_or("div").to_lowercase();
    let rest = tag[name.len()..].trim();
    let mut attrs = Vec::new();
    let mut rest = rest;
    while !rest.is_empty() {
        // A name, then `=` and a value, or no value at all, as `checked`.
        let name_end = rest.find(|ch: char| ch.is_whitespace() || ch == '=').unwrap_or(rest.len());
        let key = rest[..name_end].to_lowercase();
        rest = rest[name_end..].trim_start();
        let Some(after) = rest.strip_prefix('=') else {
            if !key.is_empty() {
                attrs.push((key, String::new()));
            }
            continue;
        };
        rest = after.trim();
        let (value, next) = if let Some(stripped) = rest.strip_prefix('"') {
            let end = stripped.find('"').unwrap_or(stripped.len());
            (stripped[..end].to_string(), stripped.get(end + 1..).unwrap_or(""))
        } else if let Some(stripped) = rest.strip_prefix('\'') {
            let end = stripped.find('\'').unwrap_or(stripped.len());
            (stripped[..end].to_string(), stripped.get(end + 1..).unwrap_or(""))
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            (rest[..end].to_string(), rest.get(end..).unwrap_or(""))
        };
        attrs.push((key, value));
        rest = next.trim();
    }
    (name, attrs)
}

fn unescape(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&#160;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace('\u{a0}', " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{join_inlines, Document};

    #[test]
    fn reader_html_marks_each_open_note_once_and_leaves_out_highlights_and_resolved_notes() {
        let run = |text: &str, marks: Marks| Inline { id: Id::new(), text: text.into(), marks };
        let noted = |note: &str| Marks { comment: Some(note.into()), ..Marks::default() };
        let mut document = Document::new(Id::new());
        document.blocks = vec![Block {
            id: Id::new(),
            kind: BlockKind::Paragraph {
                inlines: vec![
                    run("The <harbor> ", noted("check & tide")),
                    run("was", Marks { bold: true, ..noted("check & tide") }),
                    run(" quiet", Marks { highlight: Some(Highlight::Pink), ..Marks::default() }),
                    run(" and", Marks { comment_resolved: true, ..noted("done") }),
                    run(" cold.", Marks { comment_kind: NoteKind::Question, ..noted("how cold?") }),
                ],
            },
        }];
        let mut seen = Vec::new();
        let html = document.to_reader_html(&mut |note| {
            seen.push(note.to_string());
            format!("<sup>{}</sup>", seen.len())
        });
        assert_eq!(seen, ["check & tide", "Question: how cold?"], "one mark for a note over two runs");
        assert_eq!(html, "<p>The &lt;harbor&gt; <strong>was</strong><sup>1</sup> quiet and cold.<sup>2</sup></p>");
        assert!(document.to_html().contains("ws-hl"), "the editor's HTML still has the highlight");
    }

    #[test]
    fn html_round_trips_marks_and_blocks() {
        let mut doc = Document::new(Id::new());
        doc.blocks = vec![
            Block {
                id: Id::new(),
                kind: BlockKind::Heading {
                    level: 2,
                    inlines: vec![Inline::text("Title")],
                },
            },
            Block {
                id: Id::new(),
                kind: BlockKind::Paragraph {
                    inlines: vec![
                        Inline::text("Hello "),
                        Inline {
                            id: Id::new(),
                            text: "bold".into(),
                            marks: Marks {
                                bold: true,
                                ..Marks::default()
                            },
                        },
                    ],
                },
            },
            Block {
                id: Id::new(),
                kind: BlockKind::Quote {
                    inlines: vec![Inline::text("Quoted")],
                },
            },
        ];
        let html = doc.to_html();
        assert!(html.contains("<h2>Title</h2>"));
        assert!(html.contains("<strong>bold</strong>"));
        let mut restored = Document::new(doc.id);
        restored.replace_html(&html);
        assert_eq!(restored.to_plain_text(), "Title\nHello bold\nQuoted");
        let paragraph = restored.blocks[1].plain_text();
        assert_eq!(paragraph, "Hello bold");
        match &restored.blocks[1].kind {
            BlockKind::Paragraph { inlines } => {
                assert!(inlines.iter().any(|inline| inline.marks.bold && inline.text == "bold"));
            }
            _ => panic!("expected paragraph"),
        }
    }

    #[test]
    fn empty_browser_paragraph_stays_empty() {
        let mut doc = Document::new(Id::new());
        let before = doc.to_html();
        doc.replace_html("<p><br></p>");
        assert_eq!(doc.to_html(), before);
        doc.replace_html("<p>one<br>two</p>");
        assert_eq!(doc.to_plain_text(), "one\ntwo");
    }

    /// A browser shows a line break in text as a space, so a break typed in a
    /// paragraph must reach the editor as `<br>`, and come back the same.
    #[test]
    fn line_breaks_in_a_paragraph_reach_the_editor_and_come_back() {
        for text in ["one\ntwo", "\nstarts with a break", "ends with a break\n", "\n", "a\n\nb"] {
            let mut doc = Document::new(Id::new());
            doc.blocks = vec![Block::paragraph(text)];
            let html = doc.to_html();
            assert!(!html.contains('\n'), "{text:?} gave {html:?}");
            let mut back = Document::new(doc.id);
            back.replace_html(&html);
            assert_eq!(back.to_plain_text(), text, "{html:?}");
            assert_eq!(back.to_html(), html);
        }
        // An empty paragraph between two others stays, as the browser shows it.
        let mut doc = Document::new(Id::new());
        doc.replace_html("<p>a</p><p><br></p><p>b</p>");
        assert_eq!(doc.blocks.len(), 3);
        assert_eq!(doc.to_html(), "<p>a</p><p><br></p><p>b</p>");
        // Code keeps its line breaks as text.
        doc.blocks = vec![Block {
            id: Id::new(),
            kind: BlockKind::Code { inlines: vec![Inline::text("let a;\nlet b;")] },
        }];
        assert_eq!(doc.to_html(), "<pre>let a;\nlet b;</pre>");
    }

    #[test]
    fn lists_round_trip() {
        let mut doc = Document::new(Id::new());
        doc.blocks = vec![Block {
            id: Id::new(),
            kind: BlockKind::List {
                ordered: false,
                items: vec![
                    ListItem {
                        id: Id::new(),
                        inlines: vec![Inline::text("One")],
                        depth: 0,
                        task: None,
                    },
                    ListItem {
                        id: Id::new(),
                        inlines: vec![Inline::text("Two")],
                        depth: 0,
                        task: None,
                    },
                ],
            },
        }];
        let html = doc.to_html();
        let mut restored = Document::new(doc.id);
        restored.replace_html(&html);
        match &restored.blocks[0].kind {
            BlockKind::List { ordered, items } => {
                assert!(!*ordered);
                assert_eq!(items.len(), 2);
                assert_eq!(join_inlines(&items[1].inlines), "Two");
            }
            _ => panic!("expected list"),
        }
    }

    /// A nested item's list is inside the item above it, and is read back
    /// with its level, as a browser or a word processor writes it.
    #[test]
    fn nested_lists_round_trip_as_lists_inside_items() {
        let item = |depth: u8, text: &str| ListItem { id: Id::new(), inlines: vec![Inline::text(text)], depth, task: None };
        let mut doc = Document::new(Id::new());
        doc.blocks = vec![Block {
            id: Id::new(),
            kind: BlockKind::List { ordered: false, items: vec![item(0, "a"), item(1, "b"), item(2, "c"), item(0, "d")] },
        }];
        let html = doc.to_html();
        assert_eq!(html, "<ul><li>a<ul><li>b<ul><li>c</li></ul></li></ul></li><li>d</li></ul>");
        let mut restored = Document::new(doc.id);
        restored.replace_html(&html);
        let BlockKind::List { items, .. } = &restored.blocks[0].kind else { panic!("expected a list") };
        let read: Vec<(u8, String)> = items.iter().map(|item| (item.depth, join_inlines(&item.inlines))).collect();
        assert_eq!(read, [(0, "a".to_string()), (1, "b".to_string()), (2, "c".to_string()), (0, "d".to_string())]);
    }

    /// A task is marked on its item, and read back from that mark or from a
    /// checkbox in the item, as GitHub and other pages write one.
    #[test]
    fn tasks_round_trip_and_are_read_from_checkboxes() {
        let item = |task: Option<bool>, text: &str| ListItem { id: Id::new(), inlines: vec![Inline::text(text)], depth: 0, task };
        let mut doc = Document::new(Id::new());
        doc.blocks = vec![Block {
            id: Id::new(),
            kind: BlockKind::List { ordered: false, items: vec![item(Some(false), "rope"), item(Some(true), "net"), item(None, "oars")] },
        }];
        let html = doc.to_html();
        assert_eq!(html, r#"<ul><li data-task="open">rope</li><li data-task="done">net</li><li>oars</li></ul>"#);
        let tasks = |html: &str| {
            let mut read = Document::new(Id::new());
            read.replace_html(html);
            let BlockKind::List { items, .. } = &read.blocks[0].kind else { panic!("expected a list") };
            items.iter().map(|item| (item.task, join_inlines(&item.inlines).trim().to_string())).collect::<Vec<_>>()
        };
        let wanted = vec![(Some(false), "rope".to_string()), (Some(true), "net".to_string()), (None, "oars".to_string())];
        assert_eq!(tasks(&html), wanted);
        let pasted = r#"<ul><li><input type="checkbox" disabled> rope</li><li><input type="checkbox" checked disabled> net</li><li>oars</li></ul>"#;
        assert_eq!(tasks(pasted), wanted);
    }

    /// A picture is an `<img>`, closed for an ebook's pages, and read back
    /// when its path stays in the project; one from the web is left out.
    #[test]
    fn pictures_round_trip_as_img() {
        let mut doc = Document::new(Id::new());
        doc.blocks = vec![
            Block::paragraph("Before."),
            Block { id: Id::new(), kind: BlockKind::Image { src: "attachments/a/quay.png".into(), alt: "The \"quay\" & loft".into() } },
            Block::paragraph("After."),
        ];
        let html = doc.to_html();
        assert_eq!(html, r#"<p>Before.</p><img src="attachments/a/quay.png" alt="The &quot;quay&quot; &amp; loft"/><p>After.</p>"#);
        let mut read = Document::new(doc.id);
        read.replace_html(&html);
        assert!(crate::same_blocks(&read.blocks, &doc.blocks), "{:?}", read.blocks);
        read.replace_html(r#"<p>Gulls</p><img src="https://example.com/gulls.png" alt="gulls"><p>flew</p>"#);
        assert!(read.blocks.iter().all(|block| !matches!(block.kind, BlockKind::Image { .. })), "a picture from the web is left out");
    }

    #[test]
    fn links_comments_code_and_scene_breaks_round_trip() {
        let mut doc = Document::new(Id::new());
        doc.blocks = vec![
            Block {
                id: Id::new(),
                kind: BlockKind::Paragraph {
                    inlines: vec![Inline {
                        id: Id::new(),
                        text: "harbor".into(),
                        marks: Marks {
                            link: Some("https://example.com/tide".into()),
                            comment: Some("check the tide".into()),
                            ..Marks::default()
                        },
                    }],
                },
            },
            Block {
                id: Id::new(),
                kind: BlockKind::Code {
                    inlines: vec![Inline::text("let x = 1;")],
                },
            },
            Block {
                id: Id::new(),
                kind: BlockKind::SceneBreak,
            },
            Block::paragraph("After"),
        ];
        let html = doc.to_html();
        assert!(html.contains("href=\"https://example.com/tide\""));
        assert!(html.contains("data-comment=\"check the tide\""));
        assert!(html.contains("<pre>"));
        assert!(html.contains("<hr>"));
        let mut restored = Document::new(doc.id);
        restored.replace_html(&html);
        assert_eq!(restored.blocks.len(), 4);
        match &restored.blocks[0].kind {
            BlockKind::Paragraph { inlines } => {
                assert_eq!(
                    inlines[0].marks.link.as_deref(),
                    Some("https://example.com/tide")
                );
                assert_eq!(inlines[0].marks.comment.as_deref(), Some("check the tide"));
            }
            other => panic!("expected paragraph, got {other:?}"),
        }
        assert!(matches!(restored.blocks[1].kind, BlockKind::Code { .. }));
        assert!(matches!(restored.blocks[2].kind, BlockKind::SceneBreak));
        assert_eq!(restored.blocks[3].plain_text(), "After");
    }

    #[test]
    fn note_kinds_resolved_notes_and_highlights_round_trip() {
        let mut doc = Document::new(Id::new());
        doc.replace_html(concat!(
            r#"<p>The <span class="ws-comment" data-comment="which one?" data-kind="question" data-resolved="true">"#,
            r#"har<mark data-highlight="green">bor</mark></span> was <mark data-highlight="pink">quiet</mark>"#,
            r#" and <mark data-highlight="plaid">plain</mark>.</p>"#,
        ));
        let BlockKind::Paragraph { inlines } = &doc.blocks[0].kind else {
            panic!("expected paragraph");
        };
        let texts: Vec<&str> = inlines.iter().map(|inline| inline.text.as_str()).collect();
        assert_eq!(texts, ["The ", "har", "bor", " was ", "quiet", " and plain."]);
        assert_eq!(inlines[1].marks.note(), Some("which one?"));
        assert_eq!(inlines[1].marks.comment_kind, NoteKind::Question);
        assert!(inlines[1].marks.comment_resolved);
        assert!(inlines[1].marks.highlight.is_none());
        assert_eq!(inlines[2].marks.note(), Some("which one?"));
        assert_eq!(inlines[2].marks.highlight, Some(Highlight::Green));
        assert_eq!(inlines[3].marks, Marks::default());
        assert_eq!(inlines[4].marks.highlight, Some(Highlight::Pink));

        let html = doc.to_html();
        assert!(html.contains(r#"data-kind="question""#));
        assert!(html.contains(r#"data-resolved="true""#));
        assert!(html.contains(r#"title="Question: which one? (resolved)""#));
        assert!(html.contains(r#"<mark class="ws-hl" data-highlight="pink">quiet</mark>"#));
        let mut again = Document::new(doc.id);
        again.replace_html(&html);
        assert_eq!(again.to_html(), html);
        assert_eq!(again.review_items(), doc.review_items());
        assert_eq!(doc.review_items().len(), 3);
    }

    /// The editor wraps each piece of selected text on its own. This is what it
    /// sends after a note is put on text that crosses two paragraphs and a bold run.
    #[test]
    fn a_note_wrapped_piece_by_piece_is_one_item_per_paragraph() {
        let mut doc = Document::new(Id::new());
        doc.replace_html(concat!(
            r#"<p>The <mark class="ws-hl" data-highlight="green">harbor</mark> was quiet at "#,
            r#"<span class="ws-comment" data-comment="why?" data-kind="question" title="why?">dawn.</span></p>"#,
            r#"<p><span class="ws-comment" data-comment="why?" data-kind="question" title="why?">Nobody </span>"#,
            r#"<strong><span class="ws-comment" data-comment="why?" data-kind="question" title="why?">answered</span></strong> the door.</p>"#,
        ));
        let items = doc.review_items();
        let texts: Vec<&str> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(texts, ["harbor", "dawn.", "Nobody answered"]);
        assert_eq!(doc.to_plain_text(), "The harbor was quiet at dawn.\nNobody answered the door.");
    }

    #[test]
    fn script_links_are_dropped() {
        let mut doc = Document::new(Id::new());
        doc.replace_html(r#"<p><a href="javascript:alert(1)">nope</a></p>"#);
        match &doc.blocks[0].kind {
            BlockKind::Paragraph { inlines } => {
                assert_eq!(inlines[0].text, "nope");
                assert!(inlines[0].marks.link.is_none());
            }
            other => panic!("expected paragraph, got {other:?}"),
        }
    }
}
