//! Keeps the head a turn's line is shown to the model with (`Utterance::line`: "C: move the deadline", "说话人 A：…")
//! out of what it writes on the board (#437, experiment). Fourteen recorded runs ended with 89 labels starting with a
//! letter and a colon: some were the head copied ("C: move the deadline", "Speaker B: …"), some were the board's own
//! words (C:\data, A:B 比, an option A: …, someone's task). So only a head there is evidence for is taken off:
//!
//! - the line's own speaker is known only by a letter (`C`, or `Speaker C` / `说话人 C`): a named speaker or a role
//!   (Alex, 老李, PM) heading a label may be saying whose it is, and is left;
//! - the new label, of this turn's reply only, starts with that speaker's head, a colon and then a space, or a
//!   full-width colon ("C: ", "C：", "Speaker C: "): never "C:\", "C:/" or "A:B";
//! - the line itself never says that letter with a colon ("选项 A: 先上线", "A:B 是 3:2", or the head said aloud);
//! - what is left is what the line said ([`crate::spoken::names`]), and has a letter or a digit;
//! - it is a topic, an item, a note, a question or a rename (T, N, L, K, Q, R), quoted, last on its line: not a
//!   formula, an edge's words, a clip, a mark, nor a label already on the board.
//!
//! Anything else is kept as written. Only the reply to a line passes here: the transcript, typed or pasted lines,
//! a hand-made rename, commands over a circle, the board as it was and a consolidation's rewrite do not.

use crate::graph::{parse_ops, Graph, Kind, Op, Utterance};

/// The letter a speaker is known by, when that is all: "C", "Speaker C", "说话人 C" give C. None for a name or a role.
fn letter(speaker: &str) -> Option<char> {
    let s = speaker.trim();
    let tail = ["Speaker ", "说话人 ", "说话人", "說話人 ", "說話人"].iter().find_map(|head| s.strip_prefix(head)).unwrap_or(s);
    let mut chars = tail.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_uppercase() => Some(c),
        _ => None,
    }
}

/// `label` without the head of the speaker known by `letter`, when it starts with one followed by a colon and a space
/// or a full-width colon; None otherwise.
fn without_head(label: &str, letter: char) -> Option<&str> {
    for head in [format!("Speaker {letter}"), format!("说话人 {letter}"), format!("说话人{letter}"), format!("說話人 {letter}"), format!("說話人{letter}"), letter.to_string()] {
        let Some(rest) = label.strip_prefix(head.as_str()) else { continue };
        if let Some(words) = rest.strip_prefix('：') {
            return Some(words.trim_start());
        }
        // A plain colon only with a space after it: "C:\data", "C:/" and "A:B" are not heads.
        if let Some(words) = rest.strip_prefix(':').filter(|w| w.starts_with([' ', '\u{3000}'])) {
            return Some(words.trim_start());
        }
    }
    None
}

/// Whether the line itself has the letter with a colon anywhere: then a label so headed may be its own words.
fn said_with_colon(said: &str, letter: char) -> bool {
    let chars: Vec<char> = said.chars().collect();
    chars.windows(2).any(|w| w[0] == letter && matches!(w[1], ':' | '：'))
}

/// The new words an op writes, when it is one whose words may carry a head (see the module).
fn new_words(op: &Op) -> Option<&str> {
    match op {
        Op::N(words) | Op::T(words) | Op::L(_, words) | Op::K(_, words) | Op::R(_, words) | Op::Attached(Kind::Question, _, words) => Some(words),
        _ => None,
    }
}

/// `ops`, the reply to `next`, with a head copied from how `next` was shown taken off the new words that carry it, as
/// the module says; every other line as it was, in order. A reply with nothing to take off is returned as it is.
pub fn drop_speaker_heads(ops: &str, graph: &Graph, next: &Utterance) -> String {
    let Some(letter) = next.speaker.as_deref().and_then(letter) else { return ops.to_string() };
    if !ops.contains([':', '：']) || said_with_colon(&next.text, letter) {
        return ops.to_string();
    }
    let mut kept: Vec<String> = vec![];
    for line in ops.lines() {
        let parsed = parse_ops(line);
        let fixed = match parsed.as_slice() {
            [op] => new_words(op).and_then(|label| {
                let quoted = format!("「{label}」");
                let words = without_head(label, letter)?;
                let fits = line.trim_end().ends_with(&quoted)
                    && !graph.nodes.iter().any(|n| n.label == label)
                    && words.chars().any(char::is_alphanumeric)
                    && !words.contains(['「', '」'])
                    && crate::spoken::names(&next.text, words);
                fits.then(|| format!("{}「{words}」", &line.trim_end()[..line.trim_end().len() - quoted.len()]))
            }),
            _ => None,
        };
        kept.push(fixed.unwrap_or_else(|| line.to_string()));
    }
    kept.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(speaker: &str, text: &str) -> Utterance {
        Utterance { speaker: Some(speaker.into()), text: text.into(), pointing: vec![] }
    }

    fn board(ops: &str) -> Graph {
        let mut g = Graph::default();
        g.apply(&parse_ops(ops));
        g
    }

    /// The head of the line's own lettered speaker, copied into a new label of its reply, is taken off.
    #[test]
    fn a_lettered_speakers_head_copied_into_a_new_label_is_taken_off() {
        let g = board("T 「Plan」");
        for (who, line, ops, want) in [
            ("C", "Move the deadline to Friday.", "L 「Plan」 「C: move the deadline」", "L 「Plan」 「move the deadline」"),
            ("A", "接口下周三前联调完。", "T 「说话人 A：接口下周三前联调」", "T 「接口下周三前联调」"),
            ("A", "接口下周三前联调完。", "T 「A：接口下周三前联调」", "T 「接口下周三前联调」"),
            ("B", "Ship the beta on Monday.", "K n1 「Speaker B: ship the beta on Monday」", "K n1 「ship the beta on Monday」"),
            ("Speaker B", "Ship the beta on Monday.", "L n1 「Speaker B: ship the beta」", "L n1 「ship the beta」"),
            ("C", "Call it the export queue.", "R n1 「C: Export queue」", "R n1 「Export queue」"),
            ("C", "Who owns the deadline?", "Q n1 「C: who owns the deadline?」", "Q n1 「who owns the deadline?」"),
        ] {
            assert_eq!(drop_speaker_heads(ops, &g, &said(who, line)), want, "{line}");
        }
        // The other lines of the reply as they were, in order.
        let ops = "T 「Dates」\nL 「Dates」 「C: move the deadline」\nE n1 n2";
        assert_eq!(drop_speaker_heads(ops, &g, &said("C", "Move the deadline.")), "T 「Dates」\nL 「Dates」 「move the deadline」\nE n1 n2");
    }

    /// What a letter and a colon start because they are the board's own words, or may be, is kept as written.
    #[test]
    fn what_may_be_meant_is_kept() {
        let g = board("T 「Paths」\nL 「Paths」 「A: legacy import」");
        for (who, line, ops) in [
            // Paths and ratios: no space after the colon.
            ("C", "The files are in C:\\data.", "L 「Paths」 「C:\\data」"),
            ("C", "Logs go to C:/logs.", "L 「Paths」 「C:/logs」"),
            ("A", "A:B 是三比二。", "T 「A:B 比 3:2」"),
            // The line says the letter with a colon itself: an option, a dimension, or the head said aloud.
            ("A", "选项 A: 先上线再优化。", "L n1 「A: 先上线」"),
            ("C", "C: move the deadline.", "L n1 「C: move the deadline」"),
            // Someone named, or a role: whose it is may be meant.
            ("Alex", "I'll take the API.", "L n1 「Alex: take the API」"),
            ("老李", "后端我来。", "L n1 「老李：后端」"),
            ("PM", "Scope freeze Friday.", "L n1 「PM: scope freeze Friday」"),
            // Another speaker's letter: a task given to them.
            ("B", "A reviews the doc.", "L n1 「A: reviews the doc」"),
            // Not what the line said: no evidence the head is this line's.
            ("C", "Move the deadline.", "L n1 「C: lunch at noon」"),
            // Already on the board; a formula; code in an edge's words; unquoted.
            ("A", "Legacy import stays.", "L 「Paths」 「A: legacy import」"),
            ("A", "Sum it: x plus y.", "F n1 「A: x+y」"),
            ("A", "Calls the API.", "E n1 n2 「A: calls」"),
            ("A", "带钥匙。", "T A：带钥匙"),
        ] {
            assert_eq!(drop_speaker_heads(ops, &g, &said(who, line)), ops, "{line}");
        }
        let nobody = Utterance { speaker: None, text: "Move the deadline.".into(), pointing: vec![] };
        assert_eq!(drop_speaker_heads("L n1 「C: move the deadline」", &g, &nobody), "L n1 「C: move the deadline」");
    }
}
