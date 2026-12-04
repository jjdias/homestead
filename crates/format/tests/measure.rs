//! How the time to read Markdown grows: with the number of paragraphs, and
//! with the length of one paragraph. Prints the times and checks nothing,
//! so it is ignored; run it with
//! `cargo test --release -p homestead-format --test measure -- --ignored --nocapture`.

use homestead_format::markdown_to_blocks;

fn paragraph(words: usize, link: bool) -> String {
    let mut out = String::new();
    for at in 0..words {
        if at > 0 {
            out.push(' ');
        }
        if link && at % 97 == 0 {
            out.push_str("[[Note 3]]");
        } else {
            out.push_str(["the", "tide", "came", "in", "over", "harbor", "stones", "keeper"][at % 8]);
        }
    }
    out.push('.');
    out
}

fn time(what: &str, text: &str) {
    let runs = 20;
    let start = std::time::Instant::now();
    for _ in 0..runs {
        std::hint::black_box(markdown_to_blocks(text));
    }
    println!("{what:<44} {:>8.2} ms", (start.elapsed() / runs).as_secs_f64() * 1e3);
}

#[test]
#[ignore]
fn measure_reading_markdown() {
    for paragraphs in [10, 20, 40, 80] {
        let text = vec![paragraph(120, true); paragraphs].join("\n\n");
        time(&format!("{paragraphs} paragraphs of 120 words, with links"), &text);
    }
    for paragraphs in [10, 20, 40, 80] {
        let text = vec![paragraph(120, false); paragraphs].join("\n\n");
        time(&format!("{paragraphs} paragraphs of 120 words, no links"), &text);
    }
    for lines in [10, 20, 40, 80] {
        let text = vec![paragraph(120, false); lines].join("
");
        time(&format!("one paragraph over {lines} lines of 120 words"), &text);
    }
    for words in [1000, 2500, 5000, 10000] {
        time(&format!("one paragraph of {words} words, with links"), &paragraph(words, true));
    }
    for words in [250, 500, 1000, 2000] {
        time(&format!("one paragraph of {words} words, no links"), &paragraph(words, false));
    }
}
