//! Keeps what a line did not speak of from being deleted or renamed away by a command that reached for the wrong node.
//! Two turns of the same 4B on the same lines (2026-12-18):
//! - "导出报表还是给小王" moved the report (L n2 「导出报表」) and then deleted n5, the duty the report had been hung
//!   under, 「老李负责后端、接口和数据库迁移」, instead of the report's old place;
//! - "豆包交给小王和小李。" renamed the topic 「豆包」 to 「小王、小李」, and the thing to do was gone.
//!
//! So a delete of a node the line does not name, when it does not say to delete or that something was wrong, goes to
//! the one thing under that node the line does name, or does not happen. A rename that would take away a name the line
//! still says, without saying it renames, becomes an item under the node instead. A line that names what it deletes,
//! says so outright (删掉, 画错了, remove, that's wrong), or says it renames (改名, 换成, 不是…是, renamed) is taken at its
//! word.

use crate::graph::{parse_ops, Graph, Op, Ref};

/// Pairs of characters too common to tell that a line names something.
const COMMON: [&str; 24] = [
    "负责", "这个", "那个", "一个", "我们", "你们", "他们", "可以", "还是", "已经", "就是", "下周", "这周", "今天", "明天", "现在", "然后", "因为",
    "所以", "如果", "没有", "什么", "一下", "大家",
];

/// Words that say to delete something, or that what was drawn is wrong.
const DELETE_SAID: [&str; 22] = [
    "删", "去掉", "拿掉", "撤掉", "撤销", "画错", "说错", "写错", "不对", "错了", "不要了", "不用了", "不做了", "取消", "作废", "remove", "delete",
    "drop", "wrong", "scratch", "cancel", "undo",
];

/// Words that say a rename, or a correction of what something is called.
const RENAME_SAID: [&str; 21] = [
    "叫", "名字", "改名", "更名", "改成", "改为", "换成", "又称", "简称", "不是", "其实是", "应该是", "rename", "named", "call it", "called",
    "instead", "not ", "actually", "aka", "a.k.a",
];

fn han(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

/// Whether `said` names `label`: says it whole, shares a pair of Chinese characters with it that is not a common one, or
/// a word of three letters and more.
pub fn names(said: &str, label: &str) -> bool {
    let said = said.to_lowercase();
    let label = label.to_lowercase();
    let label = label.strip_prefix("结论：").or_else(|| label.strip_prefix("decided: ")).unwrap_or(&label);
    if label.trim().is_empty() {
        return false;
    }
    if said.contains(label.trim()) {
        return true;
    }
    let chars: Vec<char> = label.chars().collect();
    let pair = chars.windows(2).filter(|w| han(w[0]) && han(w[1])).map(|w| w.iter().collect::<String>()).any(|p| !COMMON.contains(&p.as_str()) && said.contains(&p));
    let words: Vec<&str> = said.split(|c: char| !c.is_alphanumeric()).collect();
    let plain = |w: &str| matches!(w, "and" | "the" | "for" | "with" | "from" | "into" | "that" | "this");
    pair || label.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w.len() >= 3 && !plain(w) && words.contains(&w))
}

/// Whether `said` says one of `words`, an English one as whole words; and whether it says one right after a "not"
/// (不要删, 别删, don't delete, do not remove), which does not count as saying it.
fn cue(said: &str, words: &[&str]) -> (bool, bool) {
    let lower = said.to_lowercase();
    let (mut yes, mut not) = (false, false);
    for w in words {
        for (at, _) in lower.match_indices(w) {
            let before = &lower[..at];
            let after = &lower[at + w.len()..];
            let whole = !w.is_ascii()
                || (!before.chars().next_back().is_some_and(|c| c.is_ascii_alphanumeric())
                    && !after.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()));
            if !whole {
                continue;
            }
            let before = before.trim_end_matches(['把', '给', ' ']);
            if ["不要", "别", "不用", "不能", "不准", "don't", "do not", "dont", "never"].iter().any(|n| before.ends_with(n)) {
                not = true;
            } else {
                yes = true;
            }
        }
    }
    (yes, not)
}

fn says_any(said: &str, words: &[&str]) -> bool {
    cue(said, words).0
}

/// `ops` with the deletes and renames that reach past what `said` speaks of put right, as the module says. The rest of
/// the reply is kept as it was, in order. A reply with neither is returned as it is, the board not copied.
pub fn keep_spoken(ops: &str, graph: &Graph, said: &str) -> String {
    let deletes_or_renames = |line: &str| matches!(line.split_whitespace().next(), Some("D" | "R"));
    if !ops.lines().any(deletes_or_renames) {
        return ops.to_string();
    }
    let mut board = graph.clone();
    let mut kept: Vec<String> = vec![];
    for line in ops.lines() {
        let parsed = parse_ops(line);
        let instead = match parsed.as_slice() {
            [Op::D(target)] => delete(&board, target, said),
            [Op::R(target, name)] => rename(&board, target, name, said),
            _ => None,
        };
        match instead {
            None => {
                board.apply(&parsed);
                kept.push(line.to_string());
            }
            Some(Some(other)) => {
                board.apply(&parse_ops(&other));
                kept.push(other);
            }
            Some(None) => {}
        }
    }
    kept.join("\n")
}

/// What becomes of a delete of `target`: None when it stands; else the line in its place, if any.
fn delete(board: &Graph, target: &Ref, said: &str) -> Option<Option<String>> {
    let id = board.peek(target)?;
    let node = board.nodes.iter().find(|n| n.id == id)?;
    let (delete_said, not_to) = cue(said, &DELETE_SAID);
    if not_to && !delete_said {
        return Some(None);
    }
    if names(said, &node.label) || node.aliases.iter().any(|a| names(said, a)) || delete_said {
        return None;
    }
    let below = board.subtree(&id);
    let named: Vec<_> = board.nodes.iter().filter(|n| n.id != id && below.contains(&n.id) && names(said, &n.label)).collect();
    Some(match named.as_slice() {
        [one] => Some(format!("D {}", one.id)),
        _ => None,
    })
}

/// What becomes of a rename of `target` to `name`: None when it stands; else the line in its place.
fn rename(board: &Graph, target: &Ref, name: &str, said: &str) -> Option<Option<String>> {
    let id = board.peek(target)?;
    let node = board.nodes.iter().find(|n| n.id == id)?;
    let old = node.label.trim();
    let still_said = said.to_lowercase().contains(&old.to_lowercase());
    if old.is_empty() || !still_said || name.contains(old) || says_any(said, &RENAME_SAID) {
        return None;
    }
    Some(Some(format!("L {id} 「{name}」")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(ops: &str) -> Graph {
        let mut g = Graph::default();
        g.apply(&parse_ops(ops));
        g
    }

    fn labels(g: &Graph) -> Vec<String> {
        g.nodes.iter().map(|n| n.label.clone()).collect()
    }

    /// A duty moved to someone else and the delete reaching for the node it hung under: the duty's old place goes, the
    /// rest of that person's work stays.
    #[test]
    fn a_delete_of_what_the_line_does_not_name_goes_to_what_it_does_or_nowhere() {
        let mut g = board("T 「分工」\nL 「分工」 「小王负责前端」\nL n1 「老李负责后端、接口和数据库迁移」\nL n3 「导出报表」");
        let said = "导出报表还是给小王，前端做导出更方便。文档先放着，下周再说。";
        let ops = keep_spoken("L n2 「导出报表」\nD n3\nK n3 「文档下周再说」", &g, said);
        assert_eq!(ops, "L n2 「导出报表」\nK n3 「文档下周再说」", "the report was moved already: nothing of n3 is named, so nothing goes");
        let ops = keep_spoken("D n3", &g, "导出报表不放这了。");
        assert_eq!(ops, "D n4", "the one thing under it the line names");
        g.apply(&parse_ops(&ops));
        assert_eq!(labels(&g), ["分工", "小王负责前端", "老李负责后端、接口和数据库迁移"]);
        // Two things under it named: which is not known, so nothing goes.
        let two = board("T 「后端」\nL n1 「接口」\nL n1 「报表接口」");
        assert_eq!(keep_spoken("D n1", &two, "接口和报表接口都给前端。"), "");
    }

    #[test]
    fn a_delete_the_line_names_or_says_outright_stands() {
        let g = board("T 「分工」\nL n1 「老李负责后端」\nL n1 「导出报表」");
        for (said, ops) in [
            ("后端先不做了。", "D n2"),
            ("老李那块去掉。", "D n2"),
            ("刚才那条画错了，删掉。", "D n2"),
            ("Scratch that, it's wrong.", "D n2"),
            ("导出报表不要了。", "D n3"),
        ] {
            assert_eq!(keep_spoken(ops, &g, said), ops, "{said}");
        }
    }

    /// A thing to do handed to two people: the thing keeps its name, the people go under it.
    #[test]
    fn a_rename_that_takes_away_what_is_still_said_puts_the_new_words_under_it() {
        let g = board("T 「豆包」\nL 「豆包」 「小王来做」");
        let ops = keep_spoken("R n1 「小王、小李」", &g, "豆包交给小王和小李。");
        assert_eq!(ops, "L n1 「小王、小李」");
        let mut after = g.clone();
        after.apply(&parse_ops(&ops));
        assert_eq!(labels(&after), ["豆包", "小王来做", "小王、小李"]);
    }

    #[test]
    fn renames_said_or_keeping_the_old_name_stand() {
        let g = board("T 「豆包」\nT 「Login page」");
        for (said, ops) in [
            ("豆包改名叫馒头。", "R n1 「馒头」"),
            ("把豆包换成馒头。", "R n1 「馒头」"),
            ("不是豆包，是包子。", "R n1 「包子」"),
            ("豆包二期。", "R n1 「豆包二期」"),
            ("就叫豆包项目吧", "R n1 「豆包项目」"),
            ("Call it the entry page instead of login page.", "R n2 「Entry page」"),
            // The old name not said: a plain rename.
            ("那个改成馒头。", "R n1 「馒头」"),
            ("包子。", "R n1 「包子」"),
        ] {
            assert_eq!(keep_spoken(ops, &g, said), ops, "{said}");
        }
    }

    /// Pointing at what was just drawn, without its name, is taken at its word; so is English.
    #[test]
    fn what_was_just_drawn_pointed_at_is_deleted_or_renamed_as_said() {
        let g = board("T 「Backend」\nL n1 「API」\nL n1 「Export report」\nT 「豆包」");
        for (said, ops) in [
            ("取消上一个。", "D n3"),
            ("上一条不要了。", "D n3"),
            ("Drop the last one.", "D n3"),
            ("Cancel that.", "D n1"),
            ("把刚才这条叫馒头。", "R n4 「馒头」"),
            ("豆包就叫馒头吧。", "R n4 「馒头」"),
            ("豆包的名字以后用馒头。", "R n4 「馒头」"),
            ("Let's rename backend to server.", "R n1 「Server」"),
            ("Backend, call it the server from now on.", "R n1 「Server」"),
            ("Call that one the exporter.", "R n3 「Exporter」"),
        ] {
            assert_eq!(keep_spoken(ops, &g, said), ops, "{said}");
        }
    }

    /// The same in English: a duty moved on, a task handed to two people.
    #[test]
    fn english_is_kept_spoken_the_same_way() {
        let g = board("T 「Lee」\nL n1 「backend, API and migrations」\nL n2 「export report」\nT 「Sam」");
        assert_eq!(keep_spoken("L n4 「export report」\nD n2", &g, "The export report goes to Sam after all."), "L n4 「export report」");
        let g = board("T 「Billing page」");
        assert_eq!(keep_spoken("R n1 「Sam, Lee」", &g, "The billing page goes to Sam and Lee."), "L n1 「Sam, Lee」");
    }

    /// Words that only look like a cue: a cue said not to, or inside another word.
    #[test]
    fn a_cue_said_not_to_or_inside_a_word_is_no_cue() {
        let g = board("T 「后端」\nL n1 「导出报表」\nT 「Billing」");
        assert_eq!(keep_spoken("D n2", &g, "导出报表不要删，挪给小王。"), "");
        assert_eq!(keep_spoken("D n3", &g, "Do not delete anything, the export moves to Dropbox."), "");
        assert_eq!(keep_spoken("R n3 「Sam」", &g, "Billing goes to Sam, the filename stays."), "L n3 「Sam」");
    }

    #[test]
    fn a_reply_with_no_delete_or_rename_is_kept_as_it_is() {
        let ops = "T 「分工」\nL n1 「小王负责前端」";
        assert_eq!(keep_spoken(ops, &Graph::default(), "随便"), ops);
    }
}
