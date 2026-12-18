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
//!
//! Two more, with who said what ([`keep_apart_from`]), from the same meeting heard as it was (2026-12-18): after
//! "002小区业主A。" from B, A's "物业主管。" (its own number lost) made B's entry "002小区业主A（物业主管）", and a later
//! "005小区业主C" was put under 002. Taken from nobody's words:
//! - words added to an entry with a code, raised by someone else than who speaks now, by a line that neither names
//!   it (its code, letter, name or kind of thing) nor says a rename or that they are one: the words are not added, and
//!   nothing is guessed in their place;
//! - one lettered or numbered entry put under another of the same kind, by a line that does not name the one above:
//!   put beside it instead, as [`keep_apart`] does.

use crate::graph::{parse_ops, Graph, Node, Op, Ref};
use crate::speakers::by_of_node;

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

/// Words that may say one person holds both, or is the same: ground for words added to someone's entry
/// ([`unclaimed`]) only. Never for making two entries one ([`another`]): "002与003不是同一个人" says the opposite.
const ONE_OF_THEM: [&str; 8] = ["兼任", "兼职", "同一个人", "同一人", "same person", "doubles as", "also serves", "is also"];

fn says_so(said: &str) -> bool {
    let lower = said.to_lowercase();
    SAID_SO.iter().any(|w| lower.contains(w))
}

fn may_be_one(said: &str) -> bool {
    let lower = said.to_lowercase();
    says_so(said) || ONE_OF_THEM.iter().any(|w| lower.contains(w))
}

/// Whether the line said names an entry called by `names`: one of them as written, its code or letter, or, with
/// `kind`, the kind of thing it is (its words without them, two characters and more).
fn names_it(names: &[&str], said: &str, kind: bool) -> bool {
    let heard = tags(said);
    let plain: String = said.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    names.iter().any(|n| {
        let t = tags(n);
        said.contains(n) || t.codes.iter().any(|c| heard.codes.contains(c)) || t.letters.iter().any(|l| heard.letters.contains(l)) || (kind && t.rest.chars().count() >= 2 && plain.contains(&t.rest))
    })
}

fn names_of(node: &Node) -> Vec<&str> {
    std::iter::once(node.label.as_str()).chain(node.aliases.iter().map(String::as_str)).collect()
}

/// Whether `name` names another entity than one called by `names`, the line said being `said`: see the module.
pub fn another(names: &[&str], name: &str, said: &str) -> bool {
    let new = tags(name);
    if !new.any() {
        return false;
    }
    if says_so(said) {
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
    keep_apart_from(ops, graph, said, None)
}

/// [`keep_apart`], knowing who said the line (`speaker`, as the transcript names them): see the module. With no
/// speaker, or none on the board's entries (`by`), only [`keep_apart`]'s cases apply.
pub fn keep_apart_from(ops: &str, graph: &Graph, said: &str, speaker: Option<&str>) -> String {
    let names = |line: &str| matches!(line.trim_start().split_whitespace().next(), Some("A" | "R" | "L"));
    if !ops.lines().any(names) {
        return ops.to_string();
    }
    let mut board = graph.clone();
    let mut kept: Vec<String> = vec![];
    for line in ops.lines() {
        let parsed = parse_ops(line);
        let changed = match parsed.as_slice() {
            [Op::R(target, name)] => apart(&board, target, name, said).or_else(|| unclaimed(&board, target, name, said, speaker)),
            [Op::A(target, name)] => apart(&board, target, name, said),
            [Op::L(parent, name)] => nested(&board, parent, name, said),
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
    beside(board, node, name)
}

/// Words added to an entry with a code that the line gives no ground for (see the module): not added.
fn unclaimed(board: &Graph, target: &Ref, name: &str, said: &str, speaker: Option<&str>) -> Option<Option<String>> {
    let id = board.peek(target)?;
    let node = board.nodes.iter().find(|n| n.id == id)?;
    let (by, speaker) = (by_of_node(node)?, speaker?);
    let added = name != node.label && name.contains(node.label.as_str());
    let ours = by == speaker || tags(&node.label).codes.is_empty() || may_be_one(said) || names_it(&names_of(node), said, true);
    (added && !ours).then_some(None)
}

/// One lettered or numbered entry put under another of the same kind, the line not naming the one above (see the
/// module): beside it instead.
fn nested(board: &Graph, parent: &Ref, name: &str, said: &str) -> Option<Option<String>> {
    let id = board.peek(parent)?;
    let node = board.nodes.iter().find(|n| n.id == id)?;
    let names = names_of(node);
    let same_kind = tags(&node.label).rest == tags(name).rest;
    // Of the same kind, the kind named is the new one's as much: only the one above named as itself counts.
    if !same_kind || !another(&names, name, said) || names_it(&names, said, false) {
        return None;
    }
    beside(board, node, name)
}

/// `name`, found to be another entity than `node`, where `node` is: in its group, under its topic, or on its own; or
/// nothing, when it is on the board already.
fn beside(board: &Graph, node: &Node, name: &str) -> Option<Option<String>> {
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

    /// Saying two are not one keeps them apart, as before the words for one person holding both were known.
    #[test]
    fn not_the_same_person_keeps_them_apart() {
        let owner = board("G 「业主」 「002小区业主A」");
        assert_eq!(keep_apart("A n1 「003物业主管」", &owner, "002与003不是同一个人。"), "G 「业主」 「003物业主管」");
        assert_eq!(keep_apart("A n1 「Owner B」", &board("N 「Owner A」"), "A and B are not the same person."), "N 「Owner B」");
        assert_eq!(keep_apart("A n1 「Owner B」", &board("N 「Owner A」"), "Owner B is also here."), "N 「Owner B」");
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

    fn raised(mut g: Graph, by: &[&str]) -> Graph {
        for (node, who) in g.nodes.iter_mut().zip(by) {
            node.extra.insert("by".into(), serde_json::Value::from(*who));
        }
        g
    }

    /// The meeting's first ten lines as heard live (2026-12-18), with what the model wrote for each; an empty reply
    /// holds its line for the next, as the app batches them, and who raised each entry is found as the app finds it.
    #[test]
    fn a_line_naming_nobody_neither_adds_to_nor_nests_under_another_s_entry() {
        use crate::graph::Utterance;
        use crate::speakers::attribute;
        let heard = [
            ("A", "001物业经理。", "A 「001」 「物业经理」"),
            ("B", "002小区业主A。", ""),
            ("A", "はい", "G 「业主」 「002小区业主A」"),
            ("A", "物业主管。", "R n1 「002小区业主A（物业主管）」"),
            ("C", "004小区业主B。", "G 「业主」 「004小区业主B」"),
            ("D", "005小区业主C。", ""),
            ("D", "啊，我们。", ""),
            ("A", "今天呢我们。", ""),
            ("D", "物业把这个。", ""),
            ("A", "はい", "L n1 「005小区业主C」"),
        ];
        let (mut g, mut turn) = (Graph::default(), vec![]);
        for (who, text, ops) in heard {
            turn.push(Utterance { speaker: Some(who.into()), text: text.into(), pointing: vec![] });
            if ops.is_empty() {
                continue;
            }
            let before = g.clone();
            g.apply(&parse_ops(&keep_apart_from(ops, &g, text, Some(who))));
            attribute(&before, &mut g, &turn);
            turn.clear();
        }
        let owners: Vec<(&str, Option<&str>, Option<&str>, Option<&str>)> =
            g.nodes.iter().filter(|n| n.label.contains("业主")).map(|n| (n.label.as_str(), n.group.as_deref(), n.parent.as_deref(), by_of_node(n))).collect();
        assert_eq!(owners, [("002小区业主A", Some("g1"), None, Some("B")), ("004小区业主B", Some("g1"), None, Some("C")), ("005小区业主C", Some("g1"), None, Some("D"))]);
        assert!(g.nodes.iter().filter(|n| n.label.contains("业主")).all(|n| n.aliases.is_empty()), "no one made another's other name");
    }

    /// What a line does give ground for still goes on: said by who raised it, naming it (its code, letter or kind), a
    /// role or one person said outright; and not knowing who speaks, or who raised it, changes nothing.
    #[test]
    fn words_with_ground_still_go_on_an_entry() {
        let owners = raised(board("G 「业主」 「002小区业主A」\nG 「业主」 「004小区业主B」"), &["B", "C"]);
        let role = "R n1 「002小区业主A（物业主管）」";
        for (who, said) in [("B", "物业主管。"), ("A", "002也是物业主管。"), ("A", "业主A是物业主管。"), ("A", "小区业主那位是物业主管。"), ("A", "他兼任物业主管。"), ("A", "他俩是同一个人。")] {
            assert_eq!(keep_apart_from(role, &owners, said, Some(who)), role, "{who}: {said}");
        }
        assert_eq!(keep_apart_from(role, &owners, "物业主管。", None), role);
        assert_eq!(keep_apart_from(role, &board("G 「业主」 「002小区业主A」"), "物业主管。", Some("A")), role, "no one known to have raised it");
        assert_eq!(keep_apart(role, &owners, "物业主管。"), role);
        // No code: a lettered plan recommended by someone else. A room renumbered, its words not added to.
        let plan = "R n1 「方案A（推荐）」";
        assert_eq!(keep_apart_from(plan, &raised(board("N 「方案A」"), &["B"]), "推荐。", Some("C")), plan);
        let room = raised(board("N 「002会议室」"), &["B"]);
        assert_eq!(keep_apart_from("R n1 「003会议室」", &room, "会议室是003。", Some("C")), "R n1 「003会议室」");
        // Put under an entry the line names, of another kind, or numbered alike with no letter: stands.
        let under = "L n1 「005小区业主C」";
        assert_eq!(keep_apart_from(under, &owners, "005是002的家属。", Some("A")), under);
        assert_eq!(keep_apart_from("L n1 「003会议室」", &room, "下面还有003会议室。", Some("A")), "L n1 「003会议室」");
        assert_eq!(keep_apart_from("L n1 「Step B」", &board("N 「Plan A」"), "Step B.", Some("A")), "L n1 「Step B」");
        // Naming only the new one, of the same kind, is not naming the one above: beside it.
        assert_eq!(keep_apart_from(under, &owners, "005小区业主C。", Some("D")), "G 「业主」 「005小区业主C」");
        // Words added with no ground: not added, and nothing guessed in their place.
        assert_eq!(keep_apart_from(&format!("T 「安保」\n{role}"), &owners, "物业主管。", Some("A")), "T 「安保」");
    }
}

