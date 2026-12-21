//! The iPad's board going on drawing while Alcyo is away (another app in front, the floating board over it, or the
//! screen locked) and the local model draws it.
//!
//! The transcript goes on there (UIBackgroundModes: audio), and a remote model goes on drawing: its requests are
//! made from the session's own thread, and the window's pump (a timer, not the display) takes in what comes back,
//! so neither needs a frame. The local model runs on the GPU, which iPadOS forbids an app in the background, ending
//! one that tries: so it used to stop on leaving, every line queueing until the app came back, then all drawn at
//! once (TestFlight, 2026-12-06).
//!
//! What iPadOS does allow is a continued processing task that asked for the GPU (iPadOS 26+, on iPads that offer
//! it, with the Background GPU Access entitlement): crates/ui/apple/background_draw.swift. It is asked for in front,
//! as listening starts, and the local model is left running on leaving only while the system runs it; refused,
//! cancelled from the system's progress view, or not offered on this iPad, the model stops in the background as it
//! did, the lines queue in order and are drawn on return, and the floating board and the Live Activity say the board
//! will catch up then ([`Gate`]).
//!
//! The task keeps running only while it shows progress: iPadOS expires one whose progress stands still (TestFlight
//! 0.36.0: at every move to the background the task had already ended, in a quiet stretch in front, so the local
//! model stopped and every line queued). So the progress counts lines heard and drawn and also a beat every few
//! seconds while wanted ([`Planner`]), which always moves it on and never finishes it. An expired task is not resumed
//! by the system, and a new one may only be asked for in front: it is asked for again then, at once on coming back
//! and, while in front, after [`RETRY`]. The task is ended with success when Alcyo ends it (listening stopped); only
//! the system expiring or the person cancelling it shows as a failure.
//!
//! Listening is not all the local model does. Stopped, a meeting may still have lines queued for the board, a summary
//! being written, a tidy, an import's drawing or its final pass: work that used to stop the moment Alcyo was left,
//! the model unloaded, and start over on return with "Loading the board model…" (TestFlight 0.36.2, item 4). So the
//! task is held for any of it ([`Work`], [`hold_task`]), asked for in front as that work starts (or kept from
//! listening, when it goes on after), and ended once it is all done, after a short [`GRACE`] so the step from one job
//! to the next does not end it and ask again. Refused or ended by the system, it is as while listening: the model
//! stops away and the work goes on once Alcyo is back.
//!
//! The CPU is no way round it: the server inside the app is built once per process with Metal (ggml reads that once,
//! crates/agent's note_metal_check), and a 4-billion-parameter model on the CPU, slowed further in the background,
//! would take minutes a line. There is no falling back to it.

use std::time::{Duration, Instant};

/// The continued processing task, as background_draw.swift says it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    None,
    /// Submitted, not started yet.
    Waiting,
    /// Running with the GPU: the local model may draw in the background.
    Running,
    /// Refused, cancelled or expired.
    Ended,
}

impl Task {
    fn from_raw(raw: i32) -> Self {
        match raw {
            1 => Task::Waiting,
            2 => Task::Running,
            3 => Task::Ended,
            _ => Task::None,
        }
    }
}

/// What to do with the task at this pump.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    Begin,
    Progress { done: u64, total: u64 },
    End,
}

/// What has the local model at work now, or has work queued for it: what the task is held for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Listening (or paused by the system, to go on).
    pub listening: bool,
    /// Lines heard (or imported, or asked to be drawn again) and not drawn yet.
    pub lines: u64,
    /// A summary being written.
    pub summary: bool,
    /// The Tidy button's model pass.
    pub tidy: bool,
    /// An import drawing the open meeting, or its final board pass.
    pub import: bool,
    /// A request to the model under way, or about to be sent (`Session::working`): a wrap-up, a scene, a retry.
    pub asking: bool,
}

/// What the task's title says it is for, the most telling first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    /// Listening, or lines to draw: the board.
    Drawing,
    Summary,
    Tidy,
    /// Anything else the model is still answering.
    Finishing,
}

impl Work {
    /// What the model is busy with, if anything.
    pub fn doing(&self) -> Option<Doing> {
        match () {
            _ if self.listening => Some(Doing::Drawing),
            _ if self.summary => Some(Doing::Summary),
            _ if self.tidy => Some(Doing::Tidy),
            _ if self.lines > 0 || self.import => Some(Doing::Drawing),
            _ if self.asking => Some(Doing::Finishing),
            _ => None,
        }
    }
}

/// What the system's progress view of the task says under its title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Under {
    /// Every line heard is on the board.
    CaughtUp,
    /// This many lines are still to draw.
    Waiting(u64),
    /// The work goes on while the app is away.
    GoingOn,
}

/// The progress view's title, by message, and what it says under it: the two never at odds. Listening with every
/// line drawn, it is listening and the board is up to date, not "drawing" over "up to date".
pub fn said(doing: Option<Doing>, listening: bool, waiting: u64) -> (&'static str, Under) {
    let lines = if waiting == 0 { Under::CaughtUp } else { Under::Waiting(waiting) };
    match doing {
        Some(Doing::Summary) => ("background-work-summary", if waiting == 0 { Under::GoingOn } else { lines }),
        Some(Doing::Tidy) => ("background-work-tidy", Under::GoingOn),
        Some(Doing::Finishing) => ("background-work-finishing", Under::GoingOn),
        Some(Doing::Drawing) | None if waiting == 0 && listening => ("background-draw-listening", Under::CaughtUp),
        // An import being drawn has no lines to count: it goes on.
        Some(Doing::Drawing) | None if waiting == 0 => ("background-draw-title", Under::GoingOn),
        Some(Doing::Drawing) | None => ("background-draw-title", lines),
    }
}

/// Should the continued processing task be held: the board drawn by the model inside the app (`local`), and work
/// for it under way or queued. Not for a remote model, which goes on in the background without it.
pub fn hold_task(local: bool, work: Work) -> bool {
    local && work.doing().is_some()
}

/// What the board stands at now: whether the task is wanted, and the lines heard and those still to draw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// Work for the local model ([`hold_task`]).
    pub wanted: bool,
    /// In front, where the task may be asked for.
    pub front: bool,
    pub heard: u64,
    pub undrawn: u64,
}

/// How often the progress moves on by a beat while nothing else changes: well inside the half a minute after which
/// iPadOS takes a task whose progress stands still as stalled.
pub const BEAT: Duration = Duration::from_secs(5);
/// While in front, how long after the task was asked for and ended (refused, expired, cancelled) it is asked for again.
pub const RETRY: Duration = Duration::from_secs(60);
/// How long a task is kept once the work is done, before it is ended: enough for the step from one job to the next
/// (listening stopped and its wrap-up asked; a summary written and the next line queued), which would otherwise end
/// it and, away, leave the next with none. Short, for the battery.
pub const GRACE: Duration = Duration::from_secs(3);

/// When to ask for the task, report its progress and end it.
#[derive(Default)]
pub struct Planner {
    /// Asked for since it was last wanted, and when: so it is ended when no longer wanted, and asked again only
    /// after [`RETRY`] or on coming back to the front.
    asked: Option<Duration>,
    /// In front at the last step: coming back from the background asks again at once for a task that ended.
    was_front: bool,
    /// The progress last reported, and when the last beat was.
    reported: Option<(u64, u64)>,
    beats: u64,
    beat_at: Option<Duration>,
    /// Since when nothing has wanted the task while it lived ([`GRACE`]).
    idle_since: Option<Duration>,
}

impl Planner {
    /// `at`: the time now, from any fixed start.
    pub fn step(&mut self, now: Wanted, supported: bool, task: Task, at: Duration) -> Step {
        let came_front = now.front && !self.was_front;
        self.was_front = now.front;
        let live = matches!(task, Task::Waiting | Task::Running);
        if !now.wanted {
            if self.asked.is_some() && live {
                let since = *self.idle_since.get_or_insert(at);
                if at.saturating_sub(since) < GRACE {
                    return Step::Nothing;
                }
            }
            (self.reported, self.beats, self.beat_at, self.idle_since) = (None, 0, None, None);
            if self.asked.take().is_some() && live {
                return Step::End;
            }
            return Step::Nothing;
        }
        self.idle_since = None;
        if !live {
            // Only in front, as iPadOS asks, and where it can have the GPU: without it the task is of no use here.
            // Never asked yet; or asked, ended since, and back in front or long enough ago.
            let again = match self.asked {
                None => true,
                Some(when) => came_front || at.saturating_sub(when) >= RETRY,
            };
            if now.front && supported && again {
                self.asked = Some(at);
                (self.reported, self.beats, self.beat_at) = (None, 0, None);
                return Step::Begin;
            }
            return Step::Nothing;
        }
        if task != Task::Running {
            return Step::Nothing;
        }
        // Lines drawn of those heard, and one more to come while listening, so it never reads as finished; and a
        // beat every few seconds on both sides, so it moves on through a quiet stretch.
        let beat_due = self.beat_at.is_none_or(|b| at.saturating_sub(b) >= BEAT);
        if beat_due {
            if self.beat_at.is_some() {
                self.beats += 1;
            }
            self.beat_at = Some(at);
        }
        let total = now.heard + 1 + self.beats;
        let done = now.heard.saturating_sub(now.undrawn) + self.beats;
        if self.reported != Some((done, total)) {
            self.reported = Some((done, total));
            return Step::Progress { done, total };
        }
        Step::Nothing
    }
}

/// Whether the local model is held back: in the background without the task running it stops, and lines queue in
/// order until the app is back or the task runs again.
#[derive(Default)]
pub struct Gate {
    paused: bool,
}

impl Gate {
    /// `Some(true)`: stop the local model now (`Session::pause_local`); `Some(false)`: let it go on
    /// (`Session::resume_local`); None: as it is.
    pub fn step(&mut self, away: bool, task: Task) -> Option<bool> {
        let pause = away && task != Task::Running;
        (pause != self.paused).then(|| {
            self.paused = pause;
            pause
        })
    }

    /// Lines wait for the app to come back.
    pub fn paused(&self) -> bool {
        self.paused
    }
}

/// The task, kept in step with listening and the board.
pub struct BackgroundDrawing {
    planner: Planner,
    pub gate: Gate,
    /// Where the planner's time starts.
    start: Instant,
}

impl Default for BackgroundDrawing {
    fn default() -> Self {
        Self { planner: Planner::default(), gate: Gate::default(), start: Instant::now() }
    }
}

impl BackgroundDrawing {
    /// Called with every pump: asks for, reports on or ends the task. `words` makes the title and subtitle the
    /// system shows, made only when wanted.
    pub fn sync(&mut self, now: Wanted, words: impl Fn() -> (String, String)) {
        let task = self.task();
        match self.planner.step(now, platform::supported(), task, self.start.elapsed()) {
            Step::Nothing => {}
            Step::Begin => {
                let (title, subtitle) = words();
                let begun = platform::begin(&title, &subtitle);
                alcyo_diag::event("model.background_task", serde_json::json!({ "begun": begun, "before": format!("{task:?}"), "front": now.front }));
            }
            Step::Progress { done, total } => {
                let (title, subtitle) = words();
                platform::progress(done, total, &title, &subtitle);
            }
            Step::End => {
                alcyo_diag::event("model.background_task", serde_json::json!({ "ended": true }));
                platform::end();
            }
        }
    }

    pub fn task(&self) -> Task {
        Task::from_raw(platform::state())
    }
}

#[cfg(target_os = "ios")]
mod platform {
    use std::ffi::{c_char, CString};

    extern "C" {
        fn alcyo_draw_task_supported() -> bool;
        fn alcyo_draw_task_begin(title: *const c_char, subtitle: *const c_char) -> bool;
        fn alcyo_draw_task_progress(done: i64, total: i64, title: *const c_char, subtitle: *const c_char);
        fn alcyo_draw_task_end();
        fn alcyo_draw_task_state() -> i32;
    }

    fn c(text: &str) -> CString {
        CString::new(text.replace('\0', "")).unwrap_or_default()
    }

    pub fn supported() -> bool {
        // SAFETY: a plain call.
        unsafe { alcyo_draw_task_supported() }
    }

    pub fn begin(title: &str, subtitle: &str) -> bool {
        let (title, subtitle) = (c(title), c(subtitle));
        // SAFETY: the strings live across the call, which copies them.
        unsafe { alcyo_draw_task_begin(title.as_ptr(), subtitle.as_ptr()) }
    }

    pub fn progress(done: u64, total: u64, title: &str, subtitle: &str) {
        let (title, subtitle) = (c(title), c(subtitle));
        // SAFETY: as above.
        unsafe { alcyo_draw_task_progress(done as i64, total as i64, title.as_ptr(), subtitle.as_ptr()) }
    }

    pub fn end() {
        // SAFETY: a plain call.
        unsafe { alcyo_draw_task_end() }
    }

    pub fn state() -> i32 {
        // SAFETY: a plain call.
        unsafe { alcyo_draw_task_state() }
    }
}

#[cfg(not(target_os = "ios"))]
mod platform {
    pub fn supported() -> bool {
        false
    }
    pub fn begin(_: &str, _: &str) -> bool {
        false
    }
    pub fn progress(_: u64, _: u64, _: &str, _: &str) {}
    pub fn end() {}
    pub fn state() -> i32 {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(front: bool, heard: u64, undrawn: u64) -> Wanted {
        Wanted { wanted: true, front, heard, undrawn }
    }

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn asked_for_in_front_as_listening_starts_and_ended_when_it_stops() {
        let mut p = Planner::default();
        assert_eq!(p.step(Wanted::default(), true, Task::None, secs(0)), Step::Nothing);
        assert_eq!(p.step(wanted(true, 0, 0), true, Task::None, secs(0)), Step::Begin);
        assert_eq!(p.step(wanted(true, 0, 0), true, Task::Waiting, secs(0)), Step::Nothing, "not asked again while it waits");
        assert_eq!(p.step(wanted(true, 0, 0), true, Task::Running, secs(1)), Step::Progress { done: 0, total: 1 });
        assert_eq!(p.step(wanted(true, 0, 0), true, Task::Running, secs(2)), Step::Nothing, "the same progress is not said again");
        assert_eq!(p.step(Wanted::default(), true, Task::Running, secs(3)), Step::Nothing, "kept a moment for the next job");
        assert_eq!(p.step(Wanted::default(), true, Task::Running, secs(3) + GRACE), Step::End);
        assert_eq!(p.step(Wanted::default(), true, Task::None, secs(7)), Step::Nothing);
        assert_eq!(p.step(wanted(true, 5, 0), true, Task::None, secs(8)), Step::Begin, "the next listening asks again");
    }

    #[test]
    fn never_asked_from_the_background_nor_where_the_gpu_is_not_offered() {
        let mut p = Planner::default();
        assert_eq!(p.step(wanted(false, 0, 0), true, Task::None, secs(0)), Step::Nothing, "away");
        assert_eq!(p.step(wanted(true, 0, 0), false, Task::None, secs(0)), Step::Nothing, "no GPU in the background on this iPad");
        assert_eq!(p.step(wanted(true, 0, 0), false, Task::None, secs(500)), Step::Nothing, "nor later");
        assert_eq!(p.step(Wanted::default(), false, Task::None, secs(500)), Step::Nothing, "nothing to end");
    }

    #[test]
    fn progress_moves_on_through_a_quiet_stretch_and_never_finishes() {
        let mut p = Planner::default();
        p.step(wanted(true, 0, 0), true, Task::None, secs(0));
        let mut last = None;
        // Ten minutes in which nobody speaks: the progress still moves on at least every beat.
        for t in 0..600 {
            if let Step::Progress { done, total } = p.step(wanted(true, 3, 0), true, Task::Running, secs(t)) {
                assert!(done < total, "never finished while wanted");
                if let Some((at, before)) = last {
                    assert!(done > before, "it moved on");
                    assert!(secs(t) - at <= BEAT, "within a beat");
                }
                last = Some((secs(t), done));
            }
        }
        assert!(last.is_some_and(|(at, _)| at >= secs(595)));
    }

    #[test]
    fn progress_is_lines_drawn_of_lines_heard_plus_the_beats() {
        let mut p = Planner::default();
        p.step(wanted(true, 0, 0), true, Task::None, secs(0));
        assert_eq!(p.step(wanted(false, 4, 3), true, Task::Running, secs(1)), Step::Progress { done: 1, total: 5 });
        assert_eq!(p.step(wanted(false, 4, 0), true, Task::Running, secs(2)), Step::Progress { done: 4, total: 5 });
        assert_eq!(p.step(wanted(false, 9, 0), true, Task::Running, secs(3)), Step::Progress { done: 9, total: 10 });
        assert_eq!(p.step(wanted(false, 9, 0), true, Task::Running, secs(6)), Step::Progress { done: 10, total: 11 }, "a beat");
        assert_eq!(p.step(wanted(false, 9, 2), true, Task::Running, secs(7)), Step::Progress { done: 8, total: 11 }, "two lines waiting again");
    }

    #[test]
    fn an_ended_task_is_asked_for_again_on_coming_back_and_after_a_while_in_front() {
        let mut p = Planner::default();
        assert_eq!(p.step(wanted(true, 0, 0), true, Task::None, secs(0)), Step::Begin);
        assert_eq!(p.step(wanted(true, 1, 0), true, Task::Running, secs(1)), Step::Progress { done: 1, total: 2 });
        // Expired in front: not asked again at every pump.
        assert_eq!(p.step(wanted(true, 3, 1), true, Task::Ended, secs(2)), Step::Nothing);
        assert_eq!(p.step(wanted(true, 3, 1), true, Task::Ended, secs(30)), Step::Nothing);
        // Still in front a while later: asked again.
        assert_eq!(p.step(wanted(true, 4, 0), true, Task::Ended, RETRY), Step::Begin);
        // Refused at once; away: never asked from the background.
        assert_eq!(p.step(wanted(false, 4, 0), true, Task::Ended, RETRY + secs(1)), Step::Nothing);
        assert_eq!(p.step(wanted(false, 6, 2), true, Task::Ended, RETRY + secs(100)), Step::Nothing);
        // Back in front: asked again at once, so the next time away has it.
        assert_eq!(p.step(wanted(true, 6, 2), true, Task::Ended, RETRY + secs(101)), Step::Begin);
        assert_eq!(p.step(wanted(true, 6, 2), true, Task::Running, RETRY + secs(102)), Step::Progress { done: 4, total: 7 }, "the beats start again");
        // Listening stops: ended by Alcyo, once the grace is over.
        assert_eq!(p.step(Wanted::default(), true, Task::Running, RETRY + secs(103)), Step::Nothing);
        assert_eq!(p.step(Wanted::default(), true, Task::Running, RETRY + secs(103) + GRACE), Step::End);
        assert_eq!(p.step(Wanted::default(), true, Task::Ended, RETRY + secs(110)), Step::Nothing, "nothing left to end");
    }

    #[test]
    fn the_progress_view_never_says_drawing_over_up_to_date() {
        assert_eq!(said(Some(Doing::Drawing), true, 0), ("background-draw-listening", Under::CaughtUp));
        assert_eq!(said(Some(Doing::Drawing), true, 3), ("background-draw-title", Under::Waiting(3)));
        assert_eq!(said(Some(Doing::Drawing), false, 2), ("background-draw-title", Under::Waiting(2)));
        assert_eq!(said(Some(Doing::Drawing), false, 0), ("background-draw-title", Under::GoingOn), "an import: no lines to count");
        assert_eq!(said(Some(Doing::Summary), false, 0), ("background-work-summary", Under::GoingOn));
        assert_eq!(said(Some(Doing::Tidy), true, 4), ("background-work-tidy", Under::GoingOn));
        for doing in [None, Some(Doing::Drawing), Some(Doing::Summary), Some(Doing::Tidy), Some(Doing::Finishing)] {
            for (listening, waiting) in [(true, 0), (false, 0), (true, 5), (false, 5)] {
                let (title, under) = said(doing, listening, waiting);
                assert!(!(title == "background-draw-title" && under == Under::CaughtUp), "{doing:?} {listening} {waiting}");
            }
        }
    }

    #[test]
    fn the_task_is_held_for_any_work_of_the_local_model_not_only_listening() {
        let none = Work::default();
        assert!(!hold_task(true, none), "nothing to do: no task, the model may go");
        for work in [
            Work { listening: true, ..none },
            Work { lines: 3, ..none },
            Work { summary: true, ..none },
            Work { tidy: true, ..none },
            Work { import: true, ..none },
            Work { asking: true, ..none },
        ] {
            assert!(hold_task(true, work), "{work:?}");
            assert!(!hold_task(false, work), "a remote model needs no task: {work:?}");
        }
        // What the system's progress view is told it is for.
        assert_eq!(Work { listening: true, summary: true, ..none }.doing(), Some(Doing::Drawing));
        assert_eq!(Work { summary: true, tidy: true, lines: 2, ..none }.doing(), Some(Doing::Summary));
        assert_eq!(Work { tidy: true, lines: 2, ..none }.doing(), Some(Doing::Tidy));
        assert_eq!(Work { lines: 2, asking: true, ..none }.doing(), Some(Doing::Drawing));
        assert_eq!(Work { import: true, ..none }.doing(), Some(Doing::Drawing));
        assert_eq!(Work { asking: true, ..none }.doing(), Some(Doing::Finishing));
        assert_eq!(none.doing(), None);
    }

    #[test]
    fn listening_stopped_with_a_summary_to_write_keeps_the_task_until_it_is_written() {
        // TestFlight 0.36.2, item 4: stop listening, the summary is being written, Alcyo is left at once.
        let mut p = Planner::default();
        let mut g = Gate::default();
        let at = |s: u64| secs(s);
        assert_eq!(p.step(wanted(true, 0, 0), true, Task::None, at(0)), Step::Begin);
        assert!(matches!(p.step(wanted(true, 6, 0), true, Task::Running, at(1)), Step::Progress { .. }));
        // Stopped; the summary is written from here on: still wanted, so the task is not ended.
        let summary = Wanted { wanted: hold_task(true, Work { summary: true, ..Work::default() }), front: true, heard: 0, undrawn: 0 };
        assert!(summary.wanted);
        assert_ne!(p.step(summary, true, Task::Running, at(2)), Step::End);
        // Away while it is written: the task runs, so the model is not stopped.
        let away = Wanted { front: false, ..summary };
        for t in 3..40 {
            assert_ne!(p.step(away, true, Task::Running, at(t)), Step::End);
            assert_eq!(g.step(true, Task::Running), None);
        }
        assert!(!g.paused());
        // Written: the task ends soon after, and with it the model may stop away.
        let done = Wanted { wanted: hold_task(true, Work::default()), front: false, heard: 0, undrawn: 0 };
        assert_eq!(p.step(done, true, Task::Running, at(40)), Step::Nothing);
        assert_eq!(p.step(done, true, Task::Running, at(40) + GRACE), Step::End);
        assert_eq!(g.step(true, Task::None), Some(true), "ended: the model is let go");
    }

    #[test]
    fn a_job_asked_for_in_front_after_listening_gets_a_task_of_its_own_and_none_lingers() {
        let mut p = Planner::default();
        let tidy = Wanted { wanted: hold_task(true, Work { tidy: true, ..Work::default() }), front: true, heard: 0, undrawn: 0 };
        let idle = Wanted { front: true, ..Wanted::default() };
        assert_eq!(p.step(idle, true, Task::None, secs(0)), Step::Nothing);
        assert_eq!(p.step(tidy, true, Task::None, secs(1)), Step::Begin, "a tidy started in front asks for it");
        assert_eq!(p.step(tidy, true, Task::Waiting, secs(1)), Step::Nothing);
        // Back to work within the grace: kept, not ended and asked again.
        assert_eq!(p.step(idle, true, Task::Running, secs(2)), Step::Nothing);
        assert!(matches!(p.step(tidy, true, Task::Running, secs(3)), Step::Progress { .. }));
        // Done for good: ended within the grace, and never left running.
        let mut ended = None;
        for t in 4..30 {
            if p.step(idle, true, Task::Running, secs(t)) == Step::End {
                ended = Some(t);
                break;
            }
        }
        assert!(ended.is_some_and(|t| secs(t) <= secs(4) + GRACE));
        // A refused task while the work goes on: asked again only on coming back or after a while, never away.
        assert_eq!(p.step(tidy, true, Task::None, secs(31)), Step::Begin);
        assert_eq!(p.step(Wanted { front: false, ..tidy }, true, Task::Ended, secs(32)), Step::Nothing);
    }

    #[test]
    fn the_local_model_stops_away_unless_the_task_runs_and_goes_on_when_back() {
        let mut g = Gate::default();
        assert_eq!(g.step(false, Task::None), None, "in front, as it is");
        assert_eq!(g.step(true, Task::Running), None, "away with the task: it goes on drawing");
        assert!(!g.paused());
        assert_eq!(g.step(true, Task::Ended), Some(true), "cancelled away: it stops at once");
        assert!(g.paused());
        assert_eq!(g.step(true, Task::Ended), None, "and is not stopped twice");
        assert_eq!(g.step(false, Task::Ended), Some(false), "back: the queued lines are drawn");
        assert_eq!(g.step(true, Task::None), Some(true), "away without a task: it stops");
        assert_eq!(g.step(true, Task::Waiting), None, "a task not yet running is no leave to use the GPU");
        assert_eq!(g.step(false, Task::Waiting), Some(false));
    }
}
