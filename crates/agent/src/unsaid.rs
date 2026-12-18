//! Keeps text nobody said off the board. A 4B model given "Alice will ship the beta on Friday." four times in four new
//! meetings wrote 「1.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0」 under the topic each time, and once 「I 1」, which
//! naming the people then made "someone 1" (v0.36.3, 2026-12-18). Neither came from anything said.
//!
//! A label is dropped only when it is one of two shapes no meeting gives, and what makes it so is not in the meeting
//! (said, in the glossary, on the board): a short group of digits and separators run on and on, or a label of nothing
//! but numbers, single letters and pronouns with a number in it nobody said. A version, an address, a count or a
//! name the meeting has stays, as does every label with a word of its own. An item that goes leaves its topic.

use alcyo_board::graph::Graph;

/// The quoted parts of one command line, as byte ranges of the text inside each 「」.
fn quotes(line: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(open) = line[from..].find('「').map(|i| from + i + '「'.len_utf8()) {
        let Some(close) = line[open..].find('」').map(|i| open + i) else { break };
        out.push(open..close);
        from = close + '」'.len_utf8();
    }
    out
}

fn cjk(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF)
}

/// A number as written: digits, with the separators of versions, times, addresses and amounts between them.
fn numeric(token: &str) -> bool {
    token.chars().any(|c| c.is_ascii_digit()) && token.chars().all(|c| c.is_ascii_digit() || ".,:/-%".contains(c))
}

/// Whether `token` stands in `text` as a whole, not as part of a longer number or word.
fn stands_in(text: &str, token: &str) -> bool {
    let joined = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '.' && token.chars().next().is_some_and(|t| t.is_ascii_digit()));
    let mut from = 0;
    while let Some(at) = text[from..].find(token).map(|i| from + i) {
        let end = at + token.len();
        let before = text[..at].chars().next_back();
        let after = text[end..].chars().next();
        // A sentence's full stop after a number is not more of it.
        let after_ends = after == Some('.') && text[end + 1..].chars().next().is_none_or(|c| !c.is_ascii_digit());
        if !joined(before) && (!joined(after) || after_ends) {
            return true;
        }
        from = at + token.len().max(1);
    }
    false
}

/// The small numbers the meeting says in words, in English or Chinese, and whether it says a larger one in words.
fn numbers_in_words(said: &str) -> (Vec<u32>, bool) {
    const EN: [&str; 21] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty"];
    const ZH: [(char, u32); 13] = [('零', 0), ('〇', 0), ('一', 1), ('二', 2), ('两', 2), ('三', 3), ('四', 4), ('五', 5), ('六', 6), ('七', 7), ('八', 8), ('九', 9), ('十', 10)];
    let lower = said.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_ascii_alphabetic()).collect();
    let mut out: Vec<u32> = EN.iter().enumerate().filter(|(_, w)| words.contains(w)).map(|(n, _)| n as u32).collect();
    out.extend(ZH.iter().filter(|(c, _)| said.contains(*c)).map(|(_, n)| *n));
    let large = ["thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety", "hundred", "thousand", "million", "billion", "percent", "half"].iter().any(|w| words.contains(w))
        || said.contains(['百', '千', '万', '亿', '半']);
    (out, large)
}

/// Whether the meeting has this number: written so, or said in words.
fn number_said(token: &str, said: &str, in_words: &(Vec<u32>, bool)) -> bool {
    if stands_in(said, token) {
        return true;
    }
    match token.parse::<u32>() {
        Ok(n) => in_words.0.contains(&n) || (n > 10 && in_words.1),
        // A number in pieces (1.5, 3:30, 20%) said in words is not worked out here: kept.
        Err(_) => in_words.1 || !in_words.0.is_empty(),
    }
}

/// A short group with a digit and a separator in it written four times and more in a row, as 「1.0.0.0.0.0」.
fn runaway(label: &str) -> Option<String> {
    let chars: Vec<char> = label.chars().collect();
    for unit in 2..=3 {
        let mut i = 0;
        while i + unit * 4 <= chars.len() {
            let group = &chars[i..i + unit];
            if group.iter().any(char::is_ascii_digit) && group.iter().any(|c| !c.is_ascii_alphanumeric()) {
                let mut times = 1;
                while i + unit * (times + 1) <= chars.len() && chars[i + unit * times..i + unit * (times + 1)] == *group {
                    times += 1;
                }
                if times >= 4 {
                    return Some(chars[i..i + unit * times].iter().collect());
                }
            }
            i += 1;
        }
    }
    None
}

/// Words that say nothing alone: pronouns and articles. A label of these, single letters and numbers has no word of
/// its own.
const EMPTY_WORDS: [&str; 15] = ["i", "me", "my", "you", "your", "we", "us", "he", "him", "she", "her", "it", "they", "the", "an"];

/// A command written as a label, as 「I n1 «to-do»」 under 「Alice ships beta on Friday」 (2026-12-18): a command's
/// letter, then a node's id nobody said.
fn command_shaped(label: &str, said: &str) -> bool {
    let mut words = label.split_whitespace();
    let (Some(letter), Some(id)) = (words.next(), words.next()) else { return false };
    let is_command = letter.len() == 1 && "NTLQFKMHIEXRAGDC".contains(letter);
    let is_id = id.len() > 1 && id.starts_with('n') && id[1..].chars().all(|c| c.is_ascii_digit());
    is_command && is_id && !stands_in(said, id)
}

/// Whether a label is text nobody said, by the shapes above.
pub fn unsaid(label: &str, said: &str) -> bool {
    if let Some(run) = runaway(label) {
        if !said.contains(&run) {
            return true;
        }
    }
    if command_shaped(label, said) {
        return true;
    }
    if label.chars().any(cjk) {
        return false;
    }
    let tokens: Vec<&str> = label
        .split(|c: char| c.is_whitespace() || "()[]{}\"'“”‘’;!?·•|*#".contains(c))
        .map(|t| t.trim_end_matches(['.', ',', ':']))
        .filter(|t| !t.is_empty())
        .collect();
    let empty = |t: &&str| numeric(t) || t.chars().count() == 1 || EMPTY_WORDS.contains(&t.to_lowercase().as_str());
    if tokens.is_empty() || !tokens.iter().all(empty) {
        return false;
    }
    let in_words = numbers_in_words(said);
    tokens.iter().any(|t| numeric(t) && !number_said(t, said, &in_words))
}

/// `ops` without the labels of [`unsaid`]. A line goes if one of its labels is such, except that an item under a
/// topic it names for the first time leaves the topic: 「L 「Alice ships beta on Friday」 「1.0.0.0.0…」」 is
/// 「T 「Alice ships beta on Friday」」.
pub fn drop_unsaid(ops: &str, graph: &Graph, said: &str) -> String {
    let on_board = |label: &str| graph.nodes.iter().any(|n| n.label == label || n.aliases.iter().any(|a| a == label));
    let mut kept: Vec<String> = vec![];
    let mut dropped = 0;
    for line in ops.lines() {
        let found = quotes(line);
        let bad: Vec<bool> = found.iter().map(|q| unsaid(&line[q.clone()], said)).collect();
        if !bad.contains(&true) {
            kept.push(line.to_string());
            continue;
        }
        let command = line.trim_start();
        if command.starts_with("L ") && found.len() == 2 && !bad[0] && bad[1] {
            let topic = &line[found[0].clone()];
            let named = kept.iter().any(|k| quotes(k).iter().any(|q| &k[q.clone()] == topic));
            if !on_board(topic) && !named {
                kept.push(format!("T 「{topic}」"));
            }
        }
        dropped += 1;
    }
    // How many only: the log is not a place for what a meeting said, or what was written in its place.
    if dropped > 0 {
        eprintln!("board: dropped {dropped} command(s) with text nobody said");
    }
    kept.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcyo_board::graph::parse_ops;

    const ALICE: &str = "Alice will ship the beta on Friday.";

    #[test]
    fn a_number_run_on_nobody_said_goes_and_its_topic_stays() {
        let ops = "L 「Alice ships beta on Friday」 「1.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0」";
        assert_eq!(drop_unsaid(ops, &Graph::default(), ALICE), "T 「Alice ships beta on Friday」");
        // Under a topic already on the board, the item goes and nothing is added.
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「Alice ships beta on Friday」"));
        assert_eq!(drop_unsaid(ops, &g, ALICE), "");
        // Wherever it is in a label with words of its own.
        assert_eq!(drop_unsaid("L n1 「Beta 1.0.0.0.0.0.0.0」", &g, ALICE), "");
    }

    #[test]
    fn a_label_of_a_pronoun_and_a_number_nobody_said_goes() {
        // Naming people would have written it "someone 1".
        assert_eq!(drop_unsaid("L 「Alice ships beta on Friday」 「I 1 」", &Graph::default(), ALICE), "T 「Alice ships beta on Friday」");
        assert_eq!(drop_unsaid("T 「Release」\nL 「Release」 「1」", &Graph::default(), ALICE), "T 「Release」");
    }

    #[test]
    fn what_the_meeting_said_stays() {
        let keep = [
            // Versions, addresses, times, amounts, counts, said so.
            ("L 「Release」 「1.0.0」", "We ship 1.0.0 on Friday."),
            ("L 「Release」 「v1.0.0.0」", "Windows wants version 1.0.0.0 in the manifest."),
            ("L 「Server」 「10.0.0.1」", "The server is at 10.0.0.1."),
            ("L 「Server」 「192.168.1.1:8080」", "Point it at 192.168.1.1:8080."),
            ("L 「Plan」 「3」", "We need three more testers."),
            ("L 「Plan」 「15:30」", "Let's meet at 15:30."),
            ("L 「Budget」 「10000000」", "预算一千万。"),
            ("L 「Budget」 「1.5」", "about one and a half days"),
            ("L 「Plan」 「B」", "Plan B, then."),
            // A label with a word of its own, numbers or not, and names.
            ("L 「Release」 「Alice ships 2 builds」", ALICE),
            ("L 「People」 「Alice」", ALICE),
            ("L 「People」 「Bo」", "Bo will help."),
            ("L 「任务」 「张三 · 发布测试版 · 周五前」", "张三负责周五前发布测试版。"),
            ("L 「任务」 「1」", "第一个任务。"),
            ("T 「Q3 goals」", "Our Q3 goals."),
            ("L 「Ops」 「Retry 3 times」", "Retry a few times."),
            ("L 「Ops」 「00:00:00:00」", "Reset it to 00:00:00:00."),
        ];
        for (ops, said) in keep {
            assert_eq!(drop_unsaid(ops, &Graph::default(), said), ops, "{ops} after {said:?}");
        }
    }

    #[test]
    fn a_command_written_as_a_label_goes_and_its_topic_stays() {
        let ops = "L 「Alice ships beta on Friday」 「I n1 «to-do» 」";
        assert_eq!(drop_unsaid(ops, &Graph::default(), ALICE), "T 「Alice ships beta on Friday」");
        assert_eq!(drop_unsaid("L n1 「K n2 「Friday」」", &Graph::default(), ALICE), "");
        // Words that only look so stay: a letter and a word, an id someone said, a grade or a model's name.
        for (ops, said) in [
            ("L 「Plan」 「A n1 option」", "We pick A n1 option."),
            ("L 「Plan」 「I need review」", "I need review."),
            ("L 「Alice ships beta on Friday」 「Alice owns the beta」", ALICE),
            ("L 「Cars」 「N 95 masks」", "N 95 masks."),
            ("L 「Cars」 「E n3 platform」", "The E n3 platform."),
        ] {
            assert_eq!(drop_unsaid(ops, &Graph::default(), said), ops, "{ops}");
        }
    }

    /// Two found in 5,609 turns of the benchmark meetings' history (2026-12-18): the first was written, the second is right.
    #[test]
    fn the_benchmark_meetings_cases() {
        // AMI IS1009d: another name for the topic, nobody said.
        assert_eq!(drop_unsaid("A 「Use one」 「 1.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0」", &Graph::default(), "So we I guess we use one."), "");
        // AISHELL-4 S_R003S03C01: room numbers said as digits, kept as the departments' other names.
        let ops = "T 「安安保部」\nT 「生产部」\nA 「003004」 「安安保部」\nA 「005」 「生产部」";
        assert_eq!(drop_unsaid(ops, &Graph::default(), "003004安安保部005生产部。"), ops);
    }

    #[test]
    fn other_lines_of_the_reply_stay_in_order() {
        let ops = "T 「Launch」\nL 「Launch」 「Alice ships beta Friday」\nL 「Launch」 「1.0.0.0.0.0.0」\nK 「Launch」 「Friday」";
        assert_eq!(drop_unsaid(ops, &Graph::default(), ALICE), "T 「Launch」\nL 「Launch」 「Alice ships beta Friday」\nK 「Launch」 「Friday」");
    }
}
