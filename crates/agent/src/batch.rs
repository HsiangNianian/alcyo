//! Lines that waited for the board model go to it in batches, several turns a request, rather than one request each.
//!
//! Lines queue whenever the model cannot take them as they come: the iPad's local model held back in the
//! background, a model starting, busy or reloading, lines sent again after failing ("Draw all again"), or an import
//! catching up. Asked one at a time, a meeting's worth of queued lines took as many requests, each reading the whole
//! board again (TestFlight 0.36.0: over thirty requests in a row after coming back). A batch is as many turns, in the
//! order they were said, as fit in the model's context window with room left for its answer: counted in tokens,
//! estimated on the high side ([`tokens`]), against [`Budget::for_model`]. Each batch is one request and one result,
//! so the lines it held are drawn, or not drawn, together, and a turn is never split between two batches. A turn too
//! long for a batch on its own goes alone; the local model's own cutting of a long line into pieces (`pieces`) still
//! applies to it.

/// What a batch may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// The most tokens the batch's own words may take in the prompt (who said them and what).
    pub tokens: u64,
    /// The most turns in one batch: the model has to answer each.
    pub turns: usize,
}

/// The local server's context window (`-c 6144` in `server_command` and the embedded server's arguments).
pub const LOCAL_CONTEXT: u64 = 6144;
/// What a local turn's prompt takes besides the new lines: the instructions and examples (about 2,800 tokens once
/// `[原文]`/`[source]` rules are stripped on non-source meetings), then the board and earlier lines.
/// `user_message_within` holds the message to `LOCAL_PROMPT_CHARS` (2,400) characters, the earlier lines to a
/// quarter of it and the board to what the lines leave but never below a third: so with longer new lines the board
/// and earlier lines take at most a third and a quarter of it, a character being a token or less for Qwen.
const LOCAL_PROMPT_BEFORE: u64 = 2_950 + 2_400 / 3 + 2_400 / 4;
/// Room for the template's own tokens and for estimates that fall short.
const LOCAL_MARGIN: u64 = 150;

/// A remote model's window is not known; every model the app offers takes 32,000 tokens or more. The board and the
/// instructions are sent whole, so the new lines are kept well within it.
const REMOTE_BATCH_TOKENS: u64 = 6_000;

/// How many operations a local reply may have for a batch of `turns` turns, as its grammar allows: eight for one,
/// four more for each turn after it, up to [`MAX_LOCAL_OPS`].
pub fn local_ops(turns: usize) -> usize {
    (8 + 4 * turns.saturating_sub(1)).min(MAX_LOCAL_OPS)
}

/// The most operations a local reply may have, whatever the batch.
pub const MAX_LOCAL_OPS: usize = 24;
/// The tokens a local reply may take for each operation: 224 for eight, as a single turn always had.
pub const LOCAL_TOKENS_PER_OP: u64 = 28;

impl Budget {
    /// The budget for the model drawing the board: the local model's window less its prompt and its answer at the
    /// most operations; a remote model's.
    pub fn for_model(local: bool) -> Self {
        if local {
            let answer = MAX_LOCAL_OPS as u64 * LOCAL_TOKENS_PER_OP;
            // The board's share of the prompt shrinks as the new lines grow (`user_message_within`), but never
            // below a third: counted whole here, so the sum stays inside the window either way.
            let tokens = LOCAL_CONTEXT.saturating_sub(LOCAL_PROMPT_BEFORE + answer + LOCAL_MARGIN).max(200);
            Budget { tokens, turns: 6 }
        } else {
            Budget { tokens: REMOTE_BATCH_TOKENS, turns: 30 }
        }
    }
}

/// How many tokens `text` takes, estimated on the high side: a Chinese, Japanese or Korean character as one (Qwen
/// takes most as one or less), any other three characters that are not spaces as one (English runs about four to
/// a token), and a space as nothing.
pub fn tokens(text: &str) -> u64 {
    let (mut wide, mut other) = (0u64, 0u64);
    for c in text.chars() {
        if c.is_whitespace() {
            continue;
        }
        if (c as u32) >= 0x2E80 {
            wide += 1;
        } else {
            other += 1;
        }
    }
    wide + other.div_ceil(3)
}

/// What a turn costs in a batch: its words, who said them, and the joining between turns.
pub fn turn_tokens(speaker: Option<&str>, text: &str) -> u64 {
    tokens(text) + speaker.map_or(0, |s| tokens(s) + 1) + 2
}

/// Split `items`, in order, into batches within `budget`: each as many items as fit, by `cost`; an item that alone
/// is over the budget goes in a batch of its own; an item that costs nothing (a remark with nothing to draw) goes
/// with the batch it falls in and does not count against the turns.
pub fn split<T>(items: Vec<T>, budget: Budget, cost: impl Fn(&T) -> u64) -> Vec<Vec<T>> {
    let mut out: Vec<Vec<T>> = vec![];
    let (mut used, mut turns) = (0u64, 0usize);
    for item in items {
        let c = cost(&item);
        let fits = out.last().is_some() && (c == 0 || (used + c <= budget.tokens && turns < budget.turns));
        if !fits {
            out.push(vec![]);
            (used, turns) = (0, 0);
        }
        used += c;
        if c > 0 {
            turns += 1;
        }
        out.last_mut().expect("a batch was just made").push(item);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_counted_on_the_high_side() {
        assert_eq!(tokens(""), 0);
        assert_eq!(tokens("网关超时"), 4);
        // "The gateway times out." is 5 tokens for Qwen; 19 letters and marks over three.
        assert_eq!(tokens("The gateway times out."), 7);
        assert!(tokens("会议室最多 18 人") >= 7);
        assert_eq!(turn_tokens(Some("B"), "网关"), 2 + 2 + 2);
    }

    #[test]
    fn the_local_budget_leaves_room_in_the_window_for_the_prompt_and_the_answer() {
        let b = Budget::for_model(true);
        assert!(b.tokens >= 200 && b.tokens <= 1_000, "{b:?}");
        assert!(LOCAL_PROMPT_BEFORE + b.tokens + MAX_LOCAL_OPS as u64 * LOCAL_TOKENS_PER_OP + LOCAL_MARGIN <= LOCAL_CONTEXT);
        assert!(Budget::for_model(false).tokens > b.tokens);
        assert_eq!(local_ops(1), 8, "one turn is asked as it always was");
        assert_eq!(local_ops(2), 12);
        assert_eq!(local_ops(50), MAX_LOCAL_OPS);
    }

    #[test]
    fn batches_keep_the_order_and_stay_within_the_budget() {
        let budget = Budget { tokens: 10, turns: 3 };
        let items = vec![("a", 4), ("b", 4), ("c", 4), ("d", 1), ("e", 1), ("f", 1), ("g", 1)];
        let batches = split(items, budget, |i| i.1);
        let names: Vec<Vec<&str>> = batches.iter().map(|b| b.iter().map(|i| i.0).collect()).collect();
        assert_eq!(names, vec![vec!["a", "b"], vec!["c", "d", "e"], vec!["f", "g"]]);
        for b in &batches {
            assert!(b.iter().map(|i| i.1).sum::<u64>() <= 10);
            assert!(b.len() <= 3);
        }
    }

    #[test]
    fn a_turn_over_the_budget_goes_alone_and_remarks_ride_along() {
        let budget = Budget { tokens: 10, turns: 2 };
        let items = vec![("a", 3), ("long", 40), ("aside", 0), ("b", 3), ("c", 3), ("aside2", 0), ("d", 3)];
        let names: Vec<Vec<&str>> = split(items, budget, |i| i.1).into_iter().map(|b| b.into_iter().map(|i| i.0).collect()).collect();
        assert_eq!(names, vec![vec!["a"], vec!["long", "aside"], vec!["b", "c", "aside2"], vec!["d"]]);
        // Nothing at all: no batch; one remark alone: a batch of it.
        assert!(split(Vec::<(&str, u64)>::new(), budget, |i| i.1).is_empty());
        assert_eq!(split(vec![("aside", 0)], budget, |i: &(&str, u64)| i.1).len(), 1);
    }

    #[test]
    fn forty_queued_lines_go_in_a_handful_of_requests() {
        let lines: Vec<String> = (0..40).map(|i| format!("第{i}句：阅览室最多十八个人，需要预约，打印机只有一台网络打印机")).collect();
        let budget = Budget::for_model(true);
        let batches = split(lines.clone(), budget, |l| turn_tokens(Some("A"), l));
        assert!(batches.len() <= 8, "{} requests", batches.len());
        assert_eq!(batches.concat(), lines, "every line, once, in order");
        assert!(batches.iter().all(|b| b.iter().map(|l| turn_tokens(Some("A"), l)).sum::<u64>() <= budget.tokens));
    }
}
