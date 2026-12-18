//! Keeps people and things the meeting numbers or letters apart from being merged into one. Going round a table,
//! "002小区业主A。" "004小区业主B。" "005小区业主C。", a 4B model made one node of all three, each later one an
//! other name (`A n1 「004小区业主B」`) of the first; with the words and speakers corrected it renamed it to the next
//! (`R n1 「003物业主管」`), the first kept as an other name (2026-12-18, a property meeting of AISHELL-4).
//!
//! Only the plain cases of that are kept apart, as a merge undone by hand is cheap and a person split in two is not:
//! - a capital letter written as a designation, straight after a word in Chinese characters (业主A, 方案B) or alone
//!   after a word (Owner A, Plan B), but never I; names with letters and none in common are two entities, while
//!   Plan A and Option A may be one;
//! - a code: three digits and more with a leading zero (002, 0315), not part of a time or a date (09:00, 2026-01-02,
//!   2026年01月02日); names with codes and none in common are two only if they say different things besides
//!   (002小区业主A, 003物业主管), as 002会议室 to 003会议室 is the same room renumbered.
//!
//! A line that says a rename or another name in words (改名, 又称, renamed, also called…) is taken at its word. An other
//! name or new name found to name another entity becomes a node of its own, where the node is (its group, its topic),
//! not a name of this one. Plain renames, versions, times, dates, numbers and amounts are left as they are.

use crate::graph::{parse_ops, Graph, Op, Ref};

/// What tells a label's entity apart: its codes and letters, as above, and the rest of it, without them.
#[derive(Debug, Default, PartialEq)]
pub struct Tags {
    pub codes: Vec<String>,
    pub letters: Vec<char>,
    pub rest: String,
}

impl Tags {
    fn any(&self) -> bool {
        !self.codes.is_empty() || !self.letters.is_empty()
    }
}

/// A label's [`Tags`].
pub fn tags(label: &str) -> Tags {
    let chars: Vec<char> = label.chars().collect();
    let mut out = Tags::default();
    let mut taken = vec![false; chars.len()];
    let part_of_date = |c: Option<&char>| c.is_some_and(|c| ":-/.,：年月日时点分秒".contains(*c));
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let before = start.checked_sub(1).map(|b| &chars[b]);
            if c == '0' && i - start >= 3 && !part_of_date(before) && !part_of_date(chars.get(i)) {
                out.codes.push(chars[start..i].iter().collect());
                taken[start..i].iter_mut().for_each(|t| *t = true);
            }
            continue;
        }
        let alone = chars.get(i + 1).is_none_or(|n| !n.is_ascii_alphanumeric());
        if c.is_ascii_uppercase() && c != 'I' && alone {
            let prev = i.checked_sub(1).map(|p| chars[p]);
            let after_word = prev.is_some_and(|p| !p.is_ascii() && p.is_alphabetic())
                || (prev == Some(' ') && i >= 2 && chars[i - 2].is_alphanumeric());
            if after_word {
                out.letters.push(c);
                taken[i] = true;
            }
        }
        i += 1;
    }
    out.rest = chars.iter().zip(&taken).filter(|(c, t)| !**t && c.is_alphanumeric()).map(|(c, _)| c.to_lowercase().to_string()).collect();
    out
}

/// Words that say a rename or another name outright: such a line is taken at its word.
const SAID_SO: [&str; 22] = [
    "改名", "更名", "改叫", "改成", "改为", "换成", "换编号", "改编号", "编号改", "又称", "也叫", "也称", "别名", "简称", "renamed", "rename",
    "now called", "also called", "also known", "aka", "a.k.a", "same as",
];

/// Whether `name` names another entity than one called by `names`, the line said being `said`: see the module.
pub fn another(names: &[&str], name: &str, said: &str) -> bool {
    let new = tags(name);
    if !new.any() {
        return false;
    }
    let lower = said.to_lowercase();
    if SAID_SO.iter().any(|w| lower.contains(w)) {
        return false;
    }
    let had: Vec<Tags> = names.iter().map(|n| tags(n)).filter(Tags::any).collect();
    if had.is_empty() {
        return false;
    }
    let shared = had.iter().any(|h| h.codes.iter().any(|c| new.codes.contains(c)) || h.letters.iter().any(|l| new.letters.contains(l)));
    if shared {
        return false;
    }
    let letters_differ = !new.letters.is_empty() && had.iter().any(|h| !h.letters.is_empty());
    let codes_differ = !new.codes.is_empty() && had.iter().any(|h| !h.codes.is_empty()) && had.iter().all(|h| h.rest != new.rest);
    letters_differ || codes_differ
}

/// `ops` with every other name or new name that names another entity ([`another`]) made a node of its own beside the
/// one it was given to: in its group, under its topic, or on its own. A new name for something already on the board
/// under that name is only dropped. The rest of the reply is kept as it was, in order. A reply giving no names, as
/// most do, is returned as it is, the board not copied.
pub fn keep_apart(ops: &str, graph: &Graph, said: &str) -> String {
    let names = |line: &str| matches!(line.trim_start().split_whitespace().next(), Some("A" | "R"));
    if !ops.lines().any(names) {
        return ops.to_string();
    }
    let mut board = graph.clone();
    let mut kept: Vec<String> = vec![];
    for line in ops.lines() {
        let parsed = parse_ops(line);
        let changed = match parsed.as_slice() {
            [Op::A(target, name) | Op::R(target, name)] => apart(&board, target, name, said),
            _ => None,
        };
        match changed {
            None => {
                board.apply(&parsed);
                kept.push(line.to_string());
            }
            Some(Some(instead)) => {
                board.apply(&parse_ops(&instead));
                kept.push(instead);
            }
            Some(None) => {}
        }
    }
    kept.join("\n")
}

/// What becomes of a line giving `target` the name `name`: None when it stands, else the line in its place, if any.
fn apart(board: &Graph, target: &Ref, name: &str, said: &str) -> Option<Option<String>> {
    let id = board.peek(target)?;
    let node = board.nodes.iter().find(|n| n.id == id)?;
    let names: Vec<&str> = std::iter::once(node.label.as_str()).chain(node.aliases.iter().map(String::as_str)).collect();
    if !another(&names, name, said) {
        return None;
    }
    if board.peek(&Ref::Name(name.to_string())).is_some() {
        return Some(None);
    }
    let group = node.group.as_ref().and_then(|g| board.groups.iter().find(|x| &x.id == g));
    Some(Some(match (group, &node.parent) {
        (Some(group), _) => format!("G 「{}」 「{name}」", group.label),
        (None, Some(parent)) => format!("L {parent} 「{name}」"),
        (None, None) => format!("N 「{name}」"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(ops: &str) -> Graph {
        let mut g = Graph::default();
        g.apply(&parse_ops(ops));
        g
    }

    fn labels(g: &Graph) -> Vec<(String, Vec<String>)> {
        g.nodes.iter().map(|n| (n.label.clone(), n.aliases.clone())).collect()
    }

    #[test]
    fn tags_are_codes_and_designating_letters() {
        let t = tags("002小区业主A（物业主管）");
        assert_eq!((t.codes, t.letters, t.rest.as_str()), (vec!["002".to_string()], vec!['A'], "小区业主物业主管"));
        assert_eq!(tags("003物业主管").codes, ["003"]);
        assert_eq!(tags("Owner B").letters, ['B']);
        assert_eq!(tags("Plan B, then").letters, ['B']);
        for none in ["物业经理", "v1.0", "1.05", "3号楼", "预算50万", "2026年", "Release 1.1", "A plan", "API", "Bob and I", "I think", "Q3", "09:00", "10:30", "2026-01-02", "2026年01月02日", "2026/03/04", "01", "007.5"] {
            assert!(!tags(none).any(), "{none}: {:?}", tags(none));
        }
    }

    /// The meeting the tester found it in, as the model drew it before and after its words and speakers were corrected.
    #[test]
    fn people_going_round_the_table_stay_apart() {
        let said = |s: &str| s.to_string();
        let mut g = Graph::default();
        for (line, ops) in [("002小区业主A。", "G 「业主」 「002小区业主A」"), ("004小区业主B。", "A n1 「004小区业主B」"), ("005小区业主C。", "A n1 「005小区业主C」")] {
            g.apply(&parse_ops(&keep_apart(ops, &g, &said(line))));
        }
        assert_eq!(labels(&g), [("002小区业主A".into(), vec![]), ("004小区业主B".into(), vec![]), ("005小区业主C".into(), vec![])]);
        assert!(g.nodes.iter().all(|n| n.group.as_deref() == Some("g1")), "each in the owners' group");

        // A role added to the same person stands; another person's code does not, nor over the old name kept.
        let first = board("G 「业主」 「002小区业主A」");
        assert_eq!(keep_apart("R n1 「002小区业主A（物业主管）」", &first, "物业主管。"), "R n1 「002小区业主A（物业主管）」");
        let corrected = board("G 「业主」 「002小区业主A」\nR n1 「002小区业主A（物业主管）」");
        assert_eq!(keep_apart("A n1 「004小区业主B」", &corrected, "004小区业主B。"), "G 「业主」 「004小区业主B」");
        assert_eq!(keep_apart("R n1 「003物业主管」", &corrected, "003物业主管。"), "G 「业主」 「003物业主管」");
        // Someone already on the board is not named twice.
        let two = board("G 「业主」 「002小区业主A」\nG 「业主」 「004小区业主B」");
        assert_eq!(keep_apart("A n1 「004小区业主B」", &two, "004小区业主B。"), "");
    }

    #[test]
    fn under_a_topic_or_on_its_own_the_other_one_is_put_beside() {
        assert_eq!(keep_apart("R n2 「方案B」", &board("T 「方案」\nL 「方案」 「方案A」"), "还有方案B。"), "L n1 「方案B」");
        assert_eq!(keep_apart("A n1 「Owner B」", &board("N 「Owner A」"), "Owner B is here."), "N 「Owner B」");
    }

    #[test]
    fn renames_names_and_updates_stand() {
        let keep = [
            // Plain renames and other names, the same letter or code, a role.
            ("N 「物业经理」", "R n1 「物业总经理」", "物业总经理。"),
            ("N 「001」", "A 「001」 「物业经理」", "001物业经理。"),
            ("N 「001物业经理」", "A n1 「001」", "001。"),
            ("N 「张三」", "A n1 「小张」", "小张。"),
            ("N 「Owner A」", "A n1 「Alice」", "Alice."),
            ("N 「Alice」", "A n1 「Owner A」", "Owner A."),
            ("N 「Plan A」", "A n1 「Option A」", "Plan A, also Option A."),
            ("N 「Plan A」", "R n1 「Option A」", "Let's say Option A."),
            // The same thing renumbered, and renames said outright.
            ("N 「002会议室」", "R n1 「003会议室」", "会议室是003。"),
            ("N 「002会议室」", "R n1 「003大会议室」", "002会议室改名叫003大会议室。"),
            ("N 「方案A」", "R n1 「方案B」", "方案A改成方案B。"),
            ("N 「Owner A」", "R n1 「Owner B」", "Owner A is renamed Owner B."),
            ("N 「Plan A」", "A n1 「Plan B」", "Plan A, also called Plan B."),
            // Times, dates, versions, numbers and amounts updated; and I is a word.
            ("N 「09:00」", "R n1 「10:30」", "改到10:30。"),
            ("N 「站会 09:00」", "R n1 「站会 10:30」", "站会10:30。"),
            ("N 「2026-01-02」", "R n1 「2026-03-04」", "2026-03-04."),
            ("N 「2026年01月02日」", "R n1 「2026年03月04日」", "2026年03月04日。"),
            ("N 「Release 1.0」", "R n1 「Release 1.1」", "1.1."),
            ("N 「v1.0.0」", "R n1 「v1.0.1」", "v1.0.1."),
            ("N 「3号楼漏水」", "R n1 「4号楼漏水」", "4号楼。"),
            ("N 「预算50万」", "R n1 「预算60万」", "60万。"),
            ("N 「Q3 goals」", "R n1 「Q4 goals」", "Q4."),
            ("N 「Bob and I」", "R n1 「Bob and me」", "Bob and me."),
            ("N 「Owner A」", "A n1 「Bob and I」", "Bob and I."),
        ];
        for (before, ops, said) in keep {
            assert_eq!(keep_apart(ops, &board(before), said), ops, "{before} then {ops} after {said:?}");
        }
    }

    #[test]
    fn the_rest_of_the_reply_is_kept_in_order() {
        let ops = "T 「安保」\nA n1 「004小区业主B」\nL 「安保」 「门禁」";
        assert_eq!(keep_apart(ops, &board("G 「业主」 「002小区业主A」"), "004小区业主B。"), "T 「安保」\nG 「业主」 「004小区业主B」\nL 「安保」 「门禁」");
        // With no other name or new name, the reply is returned as it is.
        let plain = "T 「安保」\nL 「安保」 「门禁」";
        assert_eq!(keep_apart(plain, &board("G 「业主」 「002小区业主A」"), ""), plain);
    }
}
