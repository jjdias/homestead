//! Links to notes by their title, as Obsidian writes them: `[[Mara]]`, or
//! `[[Mara|the pilot's daughter]]` to show other words. They are text in the
//! scene; the writer writes them as they are, never escaped, and the reader
//! keeps them as text, so a link reads the same in any Markdown tool that
//! knows them and as plain words in one that does not.

use homestead_document::{Block, BlockKind};

/// One `[[…]]` in a text: where it is, in characters, the note's title, and
/// the words it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WikiLink {
    pub start: usize,
    pub end: usize,
    /// The note it names: what comes before a `#`.
    pub title: String,
    /// The heading in that note it goes to, after a `#`, when it has one.
    pub heading: Option<String>,
    pub shown: String,
}

/// A link's target split at its `#`: the note's title, and the heading.
pub fn split_heading(target: &str) -> (String, Option<String>) {
    match target.split_once('#') {
        Some((title, heading)) => (title.trim().to_string(), Some(heading.trim().to_string()).filter(|heading| !heading.is_empty())),
        None => (target.trim().to_string(), None),
    }
}

/// The `[[…]]` at the start of `chars`, and how many characters it takes. The
/// title is what comes before a `|`, trimmed; nothing in it may be a bracket
/// or a line end, and it may not be empty.
pub(crate) fn link_at(chars: &[char]) -> Option<(usize, String, String)> {
    if chars.len() < 5 || chars[0] != '[' || chars[1] != '[' {
        return None;
    }
    let mut at = 2;
    while at + 1 < chars.len() {
        match chars[at] {
            ']' if chars[at + 1] == ']' => {
                let inside: String = chars[2..at].iter().collect();
                let (title, shown) = match inside.split_once('|') {
                    Some((title, shown)) => (title.trim().to_string(), shown.trim().to_string()),
                    None => (inside.trim().to_string(), inside.trim().to_string()),
                };
                return (!title.is_empty() && !shown.is_empty()).then_some((at + 2, title, shown));
            }
            '[' | ']' | '\n' => return None,
            _ => at += 1,
        }
    }
    None
}

/// Every `[[…]]` in `text`, in order.
pub fn wikilinks(text: &str) -> Vec<WikiLink> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        if let Some((length, target, shown)) = link_at(&chars[at..]) {
            let (title, heading) = split_heading(&target);
            // A link with no words of its own shows "Note > Heading", as
            // Obsidian shows it; one to a heading of no note is no link.
            let shown = match (&heading, shown == target) {
                (Some(heading), true) => format!("{title} > {heading}"),
                (None, true) => title.clone(),
                _ => shown,
            };
            if !title.is_empty() {
                found.push(WikiLink { start: at, end: at + length, title, heading, shown });
            }
            at += length;
        } else {
            at += 1;
        }
    }
    found
}

/// The link a line embeds when it is `![[Note]]` or `![[Note#Heading]]`
/// alone, with nothing else on it but spaces.
pub fn embed(line: &str) -> Option<WikiLink> {
    let inside = line.trim().strip_prefix('!')?;
    let link = wikilinks(inside).into_iter().next()?;
    (link.start == 0 && link.end == inside.chars().count()).then_some(link)
}

/// What an embed shows of a note's blocks: all of them, or the part under
/// `heading`, up to the next heading as high or higher, without the heading
/// itself. Nothing when the note has no such heading.
pub fn embedded_blocks(blocks: &[Block], heading: Option<&str>) -> Vec<Block> {
    let Some(heading) = heading else {
        return blocks.to_vec();
    };
    let level_of = |block: &Block| match block.kind {
        BlockKind::Heading { level, .. } => Some(level),
        _ => None,
    };
    let Some(start) = blocks.iter().position(|block| level_of(block).is_some() && same_title(&block.plain_text(), heading)) else {
        return Vec::new();
    };
    let level = level_of(&blocks[start]).unwrap_or(1);
    blocks[start + 1..].iter().take_while(|block| level_of(block).is_none_or(|other| other > level)).cloned().collect()
}

/// Whether two titles name the same note: case and the spaces around it do
/// not matter, as in Obsidian.
pub fn same_title(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// `text` with every link to `old` pointing at `new` instead, keeping the
/// words a `[[old|words]]` shows. Returns `None` when nothing links to `old`.
pub fn rename_wikilinks(text: &str, old: &str, new: &str) -> Option<String> {
    rewrite_links(
        text,
        |link| same_title(&link.title, old),
        // The heading stays, after the new title.
        |link, _| match &link.heading {
            Some(heading) => format!("{new}#{heading}"),
            None => new.to_string(),
        },
    )
}

/// `text` with every link to the heading `old` of the note called any of
/// `names` pointing at the heading `new` instead, keeping the note's name as
/// it is written and the words a link shows. `None` when nothing links there.
pub fn rename_heading_links(text: &str, names: &[String], old: &str, new: &str) -> Option<String> {
    rewrite_links(
        text,
        |link| names.iter().any(|name| same_title(&link.title, name)) && link.heading.as_deref().is_some_and(|heading| same_title(heading, old)),
        |_, written| format!("{}#{new}", written.split_once('#').map_or(written, |(title, _)| title).trim()),
    )
}

/// `text` with each link `pick` chooses given the target `target` makes of
/// it (from the link and its target as written), keeping the words it shows.
fn rewrite_links(text: &str, pick: impl Fn(&WikiLink) -> bool, target: impl Fn(&WikiLink, &str) -> String) -> Option<String> {
    let links: Vec<WikiLink> = wikilinks(text).into_iter().filter(|link| pick(link)).collect();
    if links.is_empty() {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    for link in links {
        out.extend(&chars[at..link.start]);
        let inside: String = chars[link.start + 2..link.end - 2].iter().collect();
        match inside.split_once('|') {
            Some((written, shown)) => out.push_str(&format!("[[{}|{shown}]]", target(&link, written))),
            None => out.push_str(&format!("[[{}]]", target(&link, &inside))),
        }
        at = link.end;
    }
    out.extend(&chars[at..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{blocks_to_markdown, markdown_to_blocks};
    use homestead_document::Document;

    /// A link to a heading names its note and the heading after `#`, and
    /// shows "Note > Heading" when it has no words of its own; a rename of
    /// the note keeps the heading.
    #[test]
    fn a_link_to_a_heading_names_its_note_and_the_heading() {
        let found = wikilinks("See [[Mara Venn#Wants]] and [[Mara Venn # Fears |what she fears]], not [[#Alone]].");
        let read: Vec<(&str, Option<&str>, &str)> = found.iter().map(|link| (link.title.as_str(), link.heading.as_deref(), link.shown.as_str())).collect();
        assert_eq!(read, [("Mara Venn", Some("Wants"), "Mara Venn > Wants"), ("Mara Venn", Some("Fears"), "what she fears")]);
        assert!(wikilinks("[[Mara]]")[0].heading.is_none());
        assert_eq!(
            rename_wikilinks("[[Mara#Wants]] and [[Mara#Fears|fears]]", "Mara", "Mara Venn").as_deref(),
            Some("[[Mara Venn#Wants]] and [[Mara Venn#Fears|fears]]")
        );
    }

    /// Renaming a heading points the links to it at the new one, by the
    /// note's title or another name, and leaves other headings' links be.
    #[test]
    fn renaming_a_heading_moves_the_links_to_it() {
        let names = vec!["Mara Venn".to_string(), "Mara".to_string()];
        assert_eq!(
            rename_heading_links("[[Mara Venn#Wants]], [[mara # wants|her wish]], [[Mara#Fears]], [[Tobin#Wants]]", &names, "Wants", "Hopes").as_deref(),
            Some("[[Mara Venn#Hopes]], [[mara#Hopes|her wish]], [[Mara#Fears]], [[Tobin#Wants]]")
        );
        assert_eq!(rename_heading_links("[[Mara]] and [[Mara#Fears]]", &names, "Wants", "Hopes"), None);
    }

    /// A line that is only `![[…]]` embeds that note, or the part of it
    /// under a heading, down to the next heading as high.
    #[test]
    fn an_embed_shows_a_note_or_the_part_under_a_heading() {
        assert_eq!(embed("  ![[Mara#Wants]] ").map(|link| (link.title, link.heading)), Some(("Mara".into(), Some("Wants".into()))));
        assert!(embed("See ![[Mara]]").is_none() && embed("![[Mara]] too").is_none() && embed("[[Mara]]").is_none());
        let blocks = markdown_to_blocks("Opening.\n\n## Wants\n\nThe sea.\n\n### Why\n\nHer father.\n\n## Fears\n\nThe hill.");
        let text = |blocks: Vec<Block>| blocks.iter().map(|block| block.plain_text()).collect::<Vec<_>>();
        assert_eq!(text(embedded_blocks(&blocks, Some("wants"))), ["The sea.", "Why", "Her father."]);
        assert_eq!(text(embedded_blocks(&blocks, None)).len(), 7);
        assert!(embedded_blocks(&blocks, Some("Home")).is_empty());
    }

    #[test]
    fn links_are_found_with_their_title_and_words() {
        let found = wikilinks("Ask [[Mara]] and [[The Pilot|the old man]], not [[ ]] or [a] or [[a\nb]].");
        let titles: Vec<(&str, &str)> = found.iter().map(|link| (link.title.as_str(), link.shown.as_str())).collect();
        assert_eq!(titles, [("Mara", "Mara"), ("The Pilot", "the old man")]);
        assert_eq!((found[0].start, found[0].end), (4, 12));
        assert!(same_title(" mara ", "Mara"));
    }

    #[test]
    fn a_link_is_written_as_it_is_and_reads_back_as_text() {
        let blocks = markdown_to_blocks("Ask [[Mara]] about [[The Pilot|the old man]], and *[[Port Ely]]*. A [bracket] stays escaped.");
        let mut document = Document::new(homestead_core::Id::new());
        document.blocks = blocks.clone();
        assert_eq!(
            document.to_plain_text(),
            "Ask [[Mara]] about [[The Pilot|the old man]], and [[Port Ely]]. A [bracket] stays escaped."
        );
        assert_eq!(
            blocks_to_markdown(&blocks),
            "Ask [[Mara]] about [[The Pilot|the old man]], and *[[Port Ely]]*. A \\[bracket\\] stays escaped.\n"
        );
    }

    #[test]
    fn renaming_keeps_the_words_a_link_shows() {
        let text = "[[Mara]] met [[mara|her]] and [[Marat]].";
        assert_eq!(rename_wikilinks(text, "Mara", "Mara Vance").unwrap(), "[[Mara Vance]] met [[Mara Vance|her]] and [[Marat]].");
        assert_eq!(rename_wikilinks(text, "Nobody", "Someone"), None);
    }

    #[test]
    fn a_link_right_before_a_bracket_is_escaped_so_it_stays_text() {
        let mut document = Document::new(homestead_core::Id::new());
        document.replace_plain_text("[[a]](b)");
        let written = blocks_to_markdown(&document.blocks);
        let read = markdown_to_blocks(&written);
        let mut again = Document::new(homestead_core::Id::new());
        again.blocks = read;
        assert_eq!(again.to_plain_text(), "[[a]](b)", "{written}");
    }
}
