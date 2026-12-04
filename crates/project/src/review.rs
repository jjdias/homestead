//! Review marks: what the page underlines, while the Review switch is on,
//! for revising. In English: the book is written in English. The program
//! keeps the lists; the page finds them in the text, as it does the unknown
//! words for spelling. Nothing here changes the text.

use serde::{Deserialize, Serialize};

/// Words that only pad a sentence, and the phrases that do. Lowercase. The
/// project's settings add to and take from this list.
pub const FILLER: [&str; 30] = [
    "just",
    "really",
    "very",
    "quite",
    "rather",
    "somewhat",
    "suddenly",
    "actually",
    "basically",
    "literally",
    "simply",
    "totally",
    "completely",
    "absolutely",
    "definitely",
    "certainly",
    "probably",
    "perhaps",
    "maybe",
    "almost",
    "nearly",
    "began to",
    "started to",
    "seemed to",
    "managed to",
    "in order to",
    "kind of",
    "sort of",
    "a bit",
    "a little",
];

/// Words too common to count as repeated. Lowercase.
pub const SMALL_WORDS: [&str; 70] = [
    "a", "an", "the", "and", "or", "but", "nor", "so", "yet", "of", "in", "on", "at", "to", "for", "from",
    "by", "with", "as", "into", "onto", "up", "down", "out", "off", "over", "then", "than", "that", "this",
    "these", "those", "it", "its", "it's", "is", "was", "were", "be", "been", "am", "are", "had", "has",
    "have", "do", "did", "not", "no", "i", "me", "my", "you", "your", "he", "him", "his", "she", "her",
    "we", "us", "our", "they", "them", "their", "what", "who", "if", "there", "said",
];

/// Words that end in -ly and are not adverbs, or are too plain to mark.
/// Lowercase.
pub const NOT_ADVERBS: [&str; 40] = [
    "only", "early", "family", "reply", "apply", "supply", "fly", "ally", "rely", "belly", "jelly",
    "holly", "lily", "silly", "ugly", "lonely", "lovely", "friendly", "likely", "unlikely", "daily",
    "weekly", "monthly", "yearly", "hourly", "elderly", "costly", "deadly", "holy", "july", "italy",
    "bully", "rally", "tally", "folly", "gully", "jolly", "woolly", "curly", "surly",
];

/// How near, in words, a word written again counts as repeated.
pub const REPEAT_SPAN: usize = 30;

/// The project's changes to the filler words: shared by every machine, as
/// the spelling words are. Missing on older projects, which use the list
/// as it is built in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewWords {
    /// Filler words and phrases this project adds. Lowercase.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<String>,
    /// Built-in ones this project does not mark. Lowercase.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
}

/// A word or phrase as the lists keep it: lowercase, one space between
/// words, a curly apostrophe made straight. Empty when there is nothing.
pub fn tidy_filler(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase().replace('’', "'")
}

impl ReviewWords {
    /// The filler words the page marks: the built-in ones less those
    /// taken away, then those added, each once.
    pub fn filler(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let built_in = FILLER.iter().map(|word| word.to_string()).filter(|word| !self.removed.contains(word));
        for word in built_in.chain(self.added.iter().cloned()) {
            if !word.is_empty() && !out.contains(&word) {
                out.push(word);
            }
        }
        out
    }

    /// The changes that make the filler words `list`, one word or phrase to
    /// a line as the settings field shows them.
    pub fn from_list(list: &str) -> Self {
        let mut wanted: Vec<String> = Vec::new();
        for word in list.lines().map(tidy_filler) {
            if !word.is_empty() && !wanted.contains(&word) {
                wanted.push(word);
            }
        }
        Self {
            added: wanted.iter().filter(|word| !FILLER.contains(&word.as_str())).cloned().collect(),
            removed: FILLER.iter().filter(|word| !wanted.iter().any(|kept| kept == *word)).map(|word| word.to_string()).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_filler_words_are_the_built_in_ones_until_changed() {
        let words = ReviewWords::default();
        assert_eq!(words.filler(), FILLER.map(String::from).to_vec());
        assert_eq!(ReviewWords::from_list(&FILLER.join("\n")), words, "the list as built in changes nothing");
    }

    #[test]
    fn a_project_adds_filler_words_and_takes_some_away() {
        let mut list: Vec<&str> = FILLER.iter().copied().filter(|word| *word != "perhaps").collect();
        list.push("  Shrugged ");
        list.push("NODDED");
        list.push("nodded");
        list.push("");
        let words = ReviewWords::from_list(&list.join("\n"));
        assert_eq!(words.added, ["shrugged", "nodded"]);
        assert_eq!(words.removed, ["perhaps"]);
        let filler = words.filler();
        assert!(!filler.contains(&"perhaps".to_string()));
        assert_eq!(filler[filler.len() - 2..], ["shrugged".to_string(), "nodded".to_string()]);
    }

    #[test]
    fn the_lists_are_lowercase_and_hold_each_word_once() {
        for list in [&FILLER[..], &SMALL_WORDS[..], &NOT_ADVERBS[..]] {
            for (index, word) in list.iter().enumerate() {
                assert_eq!(*word, tidy_filler(word), "{word}");
                assert!(!list[..index].contains(word), "{word} twice");
            }
        }
        assert!(NOT_ADVERBS.iter().all(|word| word.ends_with("ly")));
    }
}
