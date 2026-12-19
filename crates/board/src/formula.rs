//! A trial: a formula written with a few TeX commands is shown as a board would have it, by the same hand. Only
//! `\times` between two numbers, `\boxed{…}` round a result and `\revise{old}{new}` (the old words struck out,
//! the new ones after them). With `$`, each pair holds one whole formula of these and the words outside hold no
//! command; without `$`, the whole label is the formula. Anything else (another command, one inside another, a
//! command split by `$`, `$$`, a `$` without its pair or round no command, an unpaired brace, a control character
//! or one that hides or stands in for these, too long) is written as it was typed. Nothing is worked out: the
//! words are only shown, and the label is kept as typed, to be edited again.

use std::borrow::Cow;

/// How a stretch of the shown words is drawn over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deco {
    /// A box round it, with a space inside each side.
    Boxed,
    /// Struck out.
    Struck,
}

/// What a formula shows, and the stretches of it (byte ranges) drawn over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub text: String,
    pub spans: Vec<(usize, usize, Deco)>,
}

/// The longest formula, and the longest words in a box or a revision, that are read.
const LONGEST: usize = 120;
const ARGUMENT: usize = 40;

/// A character that would change what is read without being seen as itself: a control (a line break, a carriage
/// return), one of no width or that turns the writing's direction, or a full-width stand-in for `\`, `$`, `{`, `}`.
fn hidden(c: char) -> bool {
    c.is_control() || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}' | '＼' | '﹨' | '＄' | '﹩' | '｛' | '｝')
}

/// The formula as shown, if it is one of the few this reads.
pub fn parse(label: &str) -> Option<Shown> {
    if !label.contains('\\') || label.chars().count() > LONGEST || label.contains("$$") || label.chars().any(hidden) {
        return None;
    }
    let pieces: Vec<&str> = label.split('$').collect();
    if pieces.len() % 2 == 0 {
        return None;
    }
    let (mut text, mut spans) = (String::new(), vec![]);
    for (i, piece) in pieces.iter().enumerate() {
        if i % 2 == 0 && pieces.len() > 1 {
            if piece.contains(['\\', '{', '}']) {
                return None;
            }
            text.push_str(piece);
        } else {
            commands(piece, &mut text, &mut spans)?;
        }
    }
    (!text.trim().is_empty()).then_some(Shown { text, spans })
}

/// One formula of the few, written onto `text`: it must have a command in it.
fn commands(source: &str, text: &mut String, spans: &mut Vec<(usize, usize, Deco)>) -> Option<()> {
    if !source.contains('\\') {
        return None;
    }
    let (start, mut rest) = (text.len(), source);
    while let Some(at) = rest.find(['\\', '{', '}']) {
        text.push_str(&rest[..at]);
        let command = rest[at..].strip_prefix('\\')?;
        let name = &command[..command.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(command.len())];
        let mut after = &command[name.len()..];
        match name {
            "times" => {
                let number = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
                if !number(text[start..].trim_end().chars().last()) || !number(after.trim_start().chars().next()) {
                    return None;
                }
                text.push('×');
            }
            "boxed" => {
                let (inside, more) = argument(after)?;
                let from = text.len();
                text.push_str(&format!(" {inside} "));
                spans.push((from, text.len(), Deco::Boxed));
                after = more;
            }
            "revise" => {
                let (old, more) = argument(after)?;
                let (new, more) = argument(more)?;
                let from = text.len();
                text.push_str(old);
                spans.push((from, text.len(), Deco::Struck));
                text.push(' ');
                text.push_str(new);
                after = more;
            }
            _ => return None,
        }
        rest = after;
    }
    text.push_str(rest);
    Some(())
}

/// One `{…}`: plain words, not empty, not too long.
fn argument(s: &str) -> Option<(&str, &str)> {
    let s = s.strip_prefix('{')?;
    let end = s.find('}')?;
    let inside = s[..end].trim();
    (!inside.is_empty() && inside.chars().count() <= ARGUMENT && !inside.contains(['{', '\\'])).then_some((inside, &s[end + 1..]))
}

/// The words a formula is written as: shown, or as typed.
pub fn shown(label: &str) -> Cow<'_, str> {
    parse(label).map_or(Cow::Borrowed(label), |m| Cow::Owned(m.text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_commands_are_shown_and_anything_else_is_written_as_typed() {
        let times = parse(r"$30 \times 2 \times 2 = 120$").unwrap();
        assert_eq!((times.text.as_str(), times.spans.len()), ("30 × 2 × 2 = 120", 0));
        assert_eq!(shown(r"10 \times 4 = 40"), "10 × 4 = 40", "without $ too");
        assert_eq!(shown(r"饮用水 $30 \times 2 = 60$ 元"), "饮用水 30 × 2 = 60 元");
        let boxed = parse(r"合计 $\boxed{160}$ 元").unwrap();
        assert_eq!(boxed.text, "合计  160  元");
        let (a, b, deco) = boxed.spans[0];
        assert_eq!((&boxed.text[a..b], deco), (" 160 ", Deco::Boxed));
        let revise = parse(r"$\revise{图书馆南门}{东门}$").unwrap();
        assert_eq!(revise.text, "图书馆南门 东门");
        let (a, b, deco) = revise.spans[0];
        assert_eq!((&revise.text[a..b], deco), ("图书馆南门", Deco::Struck));
        let two = parse(r"$10 \times 4 = 40$ 元 合计 $\boxed{160}$ 元").unwrap();
        assert_eq!(two.text, "10 × 4 = 40 元 合计  160  元");
        // Written as typed, the label never changed: no command, another, one inside another, unpaired, a sign not
        // between numbers, an empty box; money's $ or a $ round no command, a command outside its $ or split by
        // them, $$, an odd $; a line break, a carriage return, a hidden or full-width stand-in; too long.
        let long = format!(r"\boxed{{{}}}", "9".repeat(41));
        for typed in [
            "E = mc^2",
            r"\frac{1}{2}",
            r"\boxed{\revise{a}{b}}",
            r"\boxed{{1}}",
            r"\boxed{160",
            r"160}",
            r"\revise{旧}",
            r"\revise{旧}{新}\boxed{1",
            r"x \times 2",
            r"$x\times3$",
            r"2 \times \boxed{3}",
            r"\boxed{ }",
            r"$5 至 $10，合计 \boxed{15}",
            r"费用 $\boxed{$160}",
            r"$5$ \boxed{2}",
            r"$\rev$ise{旧}{新}",
            r"$$30 \times 2$$",
            r"$\boxed{1}",
            r"$10 \times 4 = 40$ 元合计 $\boxed{160}",
            r"合计 $\boxed{100}$，比 $2 多 $8",
            "\\boxed{上\n下}",
            "\\boxed{100}\r跌",
            "\\boxed{1\u{200B}0}",
            "＼boxed{10}",
            "$\\boxed{10}＄",
            long.as_str(),
        ] {
            assert_eq!(parse(typed), None, "{typed:?}");
            assert_eq!(shown(typed), typed);
        }
        assert_eq!(parse(&format!(r"{} \times 2", "1".repeat(120))), None, "too long");
    }
}
