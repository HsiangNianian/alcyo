//! A request typed over what is circled: "改名为…", "备注…", "把这两项合为一个主题". Making one topic (or merging) goes
//! straight to that alert, its name asked and its outline shown; renaming, a note and the card's marks are read
//! without a model (`lasso::request`), and one said not to is neither done nor sent; else the model is asked with only the circled things' own
//! words (`lasso::ask`). Nothing past the circle can be shown or made (`lasso::within_circle`): a group only
//! under a name no group has, so it joins none elsewhere, and nothing taken off with what is under it unless that was
//! circled. What it
//! would change is shown first, and only Apply changes the board, as one change one undo takes back, checked again
//! under the session's lock. The request never goes into the transcript; the microphone is not touched, and while it
//! is open what is said is the meeting's.
//!
//! Whatever comes back late, or for a circle, a page or a meeting no longer there, or after what was circled changed,
//! changes nothing. A request that could not be done stays in its field, to be changed and sent again.
//!
//! A sentence said over the circle that was not understood is never guessed at by the model: opened then, the request
//! starts with its words, once (`Workbench::take_voice_draft`), and goes on as typed, sent only as above. What it
//! would change is never a removal: only the card's Remove, tapped, removes what was asked aloud.

use super::ipad_dialogs;
use super::*;
use alcyo_agent::lasso::{self, Request, Typed, Verb};
use alcyo_board::graph::Change;
use gpui_kit::{AnyElement, BoxShadow, FontWeight};

/// A request being made: what it was made over, and how far it has got.
pub(crate) struct CircleEdit {
    seq: u64,
    meeting: u64,
    page: usize,
    pointed: Vec<String>,
    before: Graph,
    phase: EditPhase,
    /// What was typed, and where it would go, when that was put in front of the user: the first Preview or Return
    /// that would send it to a model only says so, and only Send, tapped, then sends it, while those words and
    /// that place are what the card shows. Changing the words, or a failure, asks again.
    told: Option<(String, String)>,
    /// The field's words, to the letter and every space, that the phase was made for (sent by Return or a button):
    /// a change that leaves them so asks nothing again ([`asks_again`]).
    made_for: Option<gpui_kit::SharedString>,
    /// The spoken command its words were taken from, if any: a removal is then refused (`voice_may_change`), and
    /// adding that sentence to the transcript closes it.
    voice: Option<u64>,
}

impl CircleEdit {
    /// The spoken command its words were taken from.
    pub(super) fn from_voice(&self) -> Option<u64> {
        self.voice
    }
}

/// Whether a request may show and make `ops`: anything typed, but never a removal for one whose words were said, as
/// a removal said aloud is refused however it is said.
pub(crate) fn voice_may_change(voice: bool, ops: &[Op]) -> bool {
    !voice || !ops.iter().any(|op| matches!(op, Op::D(_)))
}

/// A small card over the iPad's board that takes the keys: the speaker's alert (renaming), naming one topic, or the
/// circle's request, in the order the dialog layer puts them, topmost first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Card {
    Speaker,
    Join,
    Circle,
}

/// The topmost of the cards up, as the dialog layer shows them: none while something above them is (`covered`).
pub(crate) fn top_card(covered: bool, speaker: bool, join: bool, circle: bool) -> Option<Card> {
    if covered {
        return None;
    }
    [(speaker, Card::Speaker), (join, Card::Join), (circle, Card::Circle)].into_iter().find(|(up, _)| *up).map(|(_, card)| card)
}

/// Whether the board takes the keys back once a card has closed by its own answer: only with no card left up
/// (`top_card`), so one opened by that answer keeps them.
pub(crate) fn board_gets_keys(speaker: bool, join: bool, circle: bool) -> bool {
    top_card(false, speaker, join, circle).is_none()
}

/// How a request was given: Return in its field, or the card's button tapped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Press {
    Key,
    Button,
}

/// What a request the model would read does now, where it has somewhere to go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ModelStep {
    /// Say where it goes; nothing is sent.
    Tell,
    /// Send it.
    Send,
    /// Nothing: where it goes is said, and only Send, tapped, sends it.
    Hold,
}

/// What a request for the model does, given how it was given and whether where it goes was said for these words
/// (`told`). Return never sends to a model.
pub(crate) fn model_step(press: Press, told: bool) -> ModelStep {
    match (told, press) {
        (false, _) => ModelStep::Tell,
        (true, Press::Button) => ModelStep::Send,
        (true, Press::Key) => ModelStep::Hold,
    }
}

/// Whether Return does anything at `phase`: a preview is made only by Apply, and a question asked is waited for.
fn key_acts(phase: &EditPhase) -> bool {
    matches!(phase, EditPhase::Typing | EditPhase::Failed(_))
}

/// Whether the field's words now (`now`) ask again: unless they are, to the letter and every space, those the
/// preview, failure, question or note of where it goes was made for (`made_for`). On the iPad, Return comes as a line
/// break after its Enter, which the single-line field drops and still says it changed (simulator 6a9e28b: the rename
/// read here, then taken back before Apply); any real change, a space too, still asks again.
pub(crate) fn asks_again(made_for: Option<&str>, now: &str) -> bool {
    made_for != Some(now)
}

/// Whether where `text` goes, `goes`, is what was told.
fn told_for(told: Option<&(String, String)>, text: &str, goes: Option<&str>) -> bool {
    matches!((told, goes), (Some((said, place)), Some(goes)) if said == text && place == goes)
}

pub(crate) enum EditPhase {
    /// Being typed.
    Typing,
    /// Sent to the model.
    Asking,
    /// What it would change, to be applied or not.
    Preview { ops: Vec<Op>, changes: Vec<Change> },
    /// Not done, and why, as the key of the words; the request is still there to change.
    Failed(&'static str),
}

/// Whether a request made over `pointed` in `meeting` on `page`, when the board was `before`, still holds: the same
/// meeting and page, the same circle, and nothing circled changed since.
#[allow(clippy::too_many_arguments)]
pub(crate) fn still_holds(edit_meeting: u64, edit_page: usize, edit_pointed: &[String], before: &Graph, meeting: u64, page: usize, pointed: &[String], graph: &Graph) -> bool {
    edit_meeting == meeting && edit_page == page && edit_pointed == pointed && graph.same_for(before, edit_pointed)
}

/// Which circle it is: its count (`Ink::circle_round`) and the page it is on.
pub(crate) type CircleKey = (u64, usize);

/// Whether speech over the circle is a command: only once asked for, for this very circle, on this page. Cleared,
/// drawn again (over the same things too), added to, or another page, and what anyone says is the meeting's again.
pub(crate) fn hears_voice(chosen: Option<CircleKey>, now: CircleKey, pointed: &[String]) -> bool {
    !pointed.is_empty() && chosen == Some(now)
}

/// How long before Voice was tapped speech may seem to begin and still be the command: the detector's start can lie
/// a little before the first word.
pub(crate) const VOICE_LEAD_MS: u64 = 250;

/// What Voice on the circle's card takes: the next whole stretch of speech begun after it was tapped, by its samples,
/// with its other speakers' slices (`Event::Spoken`'s `speech`, after listening stopped too), and nothing more
/// (latearm38: tapped once at 7 s, the sentence ended at 3.9 s and the two after were all taken as commands, and nothing
/// was the meeting's). Then it is off again, as it is after the command fails or is not understood, until tapped again.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum VoiceTake {
    #[default]
    Off,
    /// Tapped at `at`, on the meeting's clock: waiting for speech begun since. `before`: the last stretch of speech
    /// found begun before it, whose later slices are the meeting's too.
    Armed { at: u64, before: Option<u64> },
    /// Took this stretch of speech of this meeting (the ear's `utterance`, for its late drafts).
    Took { meeting: u64, speech: u64, utterance: usize },
    /// Done: speech is the meeting's.
    Done,
}

impl VoiceTake {
    /// Whether the card shows Voice as on: waiting for the command.
    pub(crate) fn armed(self) -> bool {
        matches!(self, Self::Armed { .. })
    }
}

/// Whether a sentence (a slice of the stretch of speech `speech`, `said` on the meeting's clock) is the command, and
/// what Voice takes after it. Ended by the tap, or begun more than a moment before it, or a slice of such: the meeting's,
/// still waiting. Once a stretch is taken, only its other slices are the command's; anything else is the meeting's and
/// ends it. With nothing to place it by (a meeting on its own clock), the first sentence is taken.
pub(crate) fn voice_takes(take: VoiceTake, meeting: u64, speech: u64, utterance: usize, said: Option<[u64; 2]>) -> (bool, VoiceTake) {
    match take {
        VoiceTake::Off | VoiceTake::Done => (false, take),
        VoiceTake::Armed { at, before } if before == Some(speech) || said.is_some_and(|[from, to]| to <= at || from + VOICE_LEAD_MS < at) => {
            (false, VoiceTake::Armed { at, before: Some(speech) })
        }
        VoiceTake::Armed { .. } => (true, VoiceTake::Took { meeting, speech, utterance }),
        VoiceTake::Took { meeting: m, speech: s, .. } if m == meeting && s == speech => (true, take),
        VoiceTake::Took { .. } => (false, VoiceTake::Done),
    }
}

/// Whether a draft is the command's words: of speech begun since Voice was tapped, or of the stretch taken, whose late
/// drafts are kept from the transcript and are no new command (`LassoCmd::finished`).
pub(crate) fn voice_hears_draft(take: VoiceTake, utterance: usize, said_from: Option<u64>) -> bool {
    match take {
        VoiceTake::Armed { at, .. } => !said_from.is_some_and(|from| from + VOICE_LEAD_MS < at),
        VoiceTake::Took { utterance: u, .. } => u == utterance,
        VoiceTake::Off | VoiceTake::Done => false,
    }
}

impl Workbench {
    /// The circle on screen now ([`CircleKey`]).
    pub(super) fn circle_key(&self) -> CircleKey {
        (self.ink.borrow().circle_round, self.live.page())
    }

    /// Open the request, its field taking the keyboard only now.
    pub(super) fn open_circle_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pointed = self.ink.borrow().pointed.clone();
        if pointed.is_empty() || !self.editable() || self.replay.is_some() {
            return;
        }
        // Typing, speech is the meeting's again, and stays so.
        self.circle_voice = None;
        // A new request starts empty: nothing typed over another circle is kept. Or with the sentence just said over
        // this circle and not understood, once, to be read over and changed before anything is sent or done. Its
        // example is of what works on what is circled: renaming one thing, or making several one topic.
        // On the desktop speech is never the circle's: nothing said is taken into the request.
        let draft = if crate::platform::ipad_layout() { self.take_voice_draft() } else { None };
        let example = t(super::ipad_card::request_example(&self.live.graph, &pointed));
        let words = draft.as_ref().map_or(String::new(), |(words, _)| words.clone());
        self.circle_request.update(cx, |state, cx| {
            state.set_value(words, window, cx);
            state.set_placeholder(example, window, cx);
            state.focus(window, cx);
        });
        self.circle_edit = Some(CircleEdit { seq: 0, meeting: self.session().meeting(), page: self.live.page(), pointed, before: self.live.graph.clone(), phase: EditPhase::Typing, told: None, made_for: None, voice: draft.map(|(_, seq)| seq) });
        cx.notify();
    }

    fn circle_edit_holds(&self, edit: &CircleEdit) -> bool {
        let pointed = self.ink.borrow().pointed.clone();
        self.editable() && still_holds(edit.meeting, edit.page, &edit.pointed, &edit.before, self.session().meeting(), self.live.page(), &pointed, &self.live.graph)
    }

    /// What is typed changed: a preview, a failure or a question to the model was of what was sent, so it goes, the
    /// words staying. An answer still on its way is then no one's ([`Workbench::circle_edit_asked`]). Not when the
    /// words are still those it was made for, to the letter ([`asks_again`]).
    pub(super) fn circle_request_changed(&mut self, cx: &mut Context<Self>) {
        // The field's words are read only when there are words to hold them to: `value` copies them all.
        if let Some(made) = self.circle_edit.as_ref().and_then(|e| e.made_for.as_deref()) {
            if !asks_again(Some(made), &self.circle_request.read(cx).value()) {
                return;
            }
        }
        self.circle_request_asks_again(cx);
    }

    /// What was made for the words goes, they staying, as their change asks.
    fn circle_request_asks_again(&mut self, cx: &mut Context<Self>) {
        if let Some(edit) = self.circle_edit.as_mut() {
            edit.seq = 0;
            edit.phase = EditPhase::Typing;
            edit.told = None;
            edit.made_for = None;
        }
        cx.notify();
    }

    /// Send what was typed: one topic goes to its alert; what the card does is read here; else the model is asked,
    /// only by Send tapped once where it goes was said for these words (`model_step`). Return over a preview, or
    /// while asking, does nothing: a preview is made only by Apply.
    pub(super) fn send_circle_edit(&mut self, press: Press, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.circle_request.read(cx).value();
        let text = typed.trim().to_string();
        let Some(edit) = self.circle_edit.as_ref() else { return };
        if text.is_empty() || matches!(edit.phase, EditPhase::Asking) || (press == Press::Key && !key_acts(&edit.phase)) {
            return;
        }
        // What comes of this is for these words as they are in the field.
        if let Some(edit) = self.circle_edit.as_mut() {
            edit.made_for = Some(typed);
        }
        let Some(edit) = self.circle_edit.as_ref() else { return };
        if !self.circle_edit_holds(edit) {
            self.circle_edit_failed("circle-edit-changed", cx);
            return;
        }
        let pointed = edit.pointed.clone();
        // Read as the "goes where" note reads it (read_here): one reading, here, with no model.
        let command = match lasso::request(&text, &pointed) {
            // One topic: its own alert, named if the request named it, its outline shown before it is made.
            // What can be neither renamed nor made one topic says why here, rather than open an alert of none.
            Request::Typed(Typed::OneTopic(title)) => {
                if let Some(why) = self.circle_naming_refused(&pointed) {
                    self.circle_edit_failed(why, cx);
                    return;
                }
                self.close_circle_edit(window, cx);
                self.open_join(pointed, title, window, cx);
                return;
            }
            // A name and a note typed as such are written as typed: no one is named from them, as from what was said.
            Request::Typed(Typed::Rename(name)) => {
                match super::ipad_card::naming(&self.live.graph, &pointed) {
                    super::ipad_card::Naming::Rename(id) => self.circle_edit_preview(vec![Op::Spelled(Ref::Id(id), name)], cx),
                    _ => self.circle_edit_failed("circle-edit-rename-one", cx),
                }
                return;
            }
            // Beside the first circled, as the card's Note is.
            Request::Typed(Typed::Note(words)) => {
                let ops = pointed.first().map(|first| vec![Op::K(Ref::Id(first.clone()), words)]).unwrap_or_default();
                self.circle_edit_preview(ops, cx);
                return;
            }
            // Said not to, or not plainly: nothing done and nothing sent; the words stay, to change, or the card's
            // buttons do it.
            Request::Unclear => {
                self.circle_edit_failed("circle-edit-unclear", cx);
                return;
            }
            Request::Command(command) => Some(command),
            Request::Model => None,
        };
        match command {
            Some(command) if command.verb == Verb::NewBoard => self.circle_edit_failed("circle-edit-use-button", cx),
            // Merging is made one topic, its name asked and its outline shown first.
            Some(command) if command.verb == Verb::Join => match self.circle_naming_refused(&pointed) {
                Some(why) => self.circle_edit_failed(why, cx),
                None => {
                    self.close_circle_edit(window, cx);
                    self.open_join(pointed, None, window, cx);
                }
            },
            // A group over plain text would show nothing: said, with what to do instead.
            Some(command) if command.verb == Verb::Group && super::ipad_card::group_is_plain(&self.live.graph, &pointed) => {
                let why = super::ipad_card::plain_group_guide(&self.live.graph, &pointed);
                self.circle_edit_failed(why, cx)
            }
            // A group (分组, 编组, group) is shown and made as the button makes it, under a name no group has yet.
            Some(command) => {
                let group = lasso::fresh_group_name(&self.live.graph, t("ipad-group-name"));
                let ops = command.ops(&pointed, &group, t("ipad-note-text"));
                let ops = self.session().name_command(ops, &text);
                self.circle_edit_preview(ops, cx);
            }
            // More than the model may be asked about at once: said, not cut down to what fits.
            None if !model_may_take(pointed.len()) => self.circle_edit_failed("circle-too-many-for-model", cx),
            // Where it goes is said first, and nothing is sent; then only Send, tapped, sends these words there.
            // Nowhere known to send it (no model set up, as far as this view knows): said, and nothing is asked of the
            // session, which would start a model.
            None => {
                let Some(goes) = self.circle_edit_goes(cx) else {
                    self.circle_edit_failed("circle-edit-no-model", cx);
                    return;
                };
                match model_step(press, self.circle_edit_told(cx)) {
                    ModelStep::Tell => {
                        if let Some(edit) = self.circle_edit.as_mut() {
                            edit.told = Some((text.clone(), goes));
                            edit.phase = EditPhase::Typing;
                        }
                        cx.notify();
                        return;
                    }
                    ModelStep::Hold => return,
                    ModelStep::Send => {}
                }
                self.lasso_seq += 1;
                let seq = self.lasso_seq;
                if let Some(edit) = self.circle_edit.as_mut() {
                    edit.seq = seq;
                    edit.phase = EditPhase::Asking;
                }
                self.session().command(seq, text, pointed);
                cx.notify();
            }
        }
    }

    /// Why what is circled can be neither renamed nor made one topic (`ipad_card::naming`), as the key of its words.
    fn circle_naming_refused(&self, pointed: &[String]) -> Option<&'static str> {
        match super::ipad_card::naming(&self.live.graph, pointed) {
            super::ipad_card::Naming::Refused(why) => Some(super::ipad_join::refused_key(&why)),
            _ => None,
        }
    }

    /// Whether the model's answer `seq` is this request's: else it is the spoken command's, or no one's.
    pub(super) fn circle_edit_asked(&self, seq: u64) -> bool {
        self.circle_edit.as_ref().is_some_and(|e| e.seq == seq && matches!(e.phase, EditPhase::Asking))
    }

    /// The model's reading came back: shown as what it would change, if the request still holds and it changes
    /// anything; else said.
    pub(super) fn circle_edit_answered(&mut self, ops: Result<Vec<Op>, String>, cx: &mut Context<Self>) {
        let Some(edit) = self.circle_edit.as_ref() else { return };
        if !self.circle_edit_holds(edit) {
            self.circle_edit_failed("circle-edit-changed", cx);
            return;
        }
        let text = self.circle_request.read(cx).value().trim().to_string();
        match ops {
            Ok(ops) if !ops.is_empty() => {
                let ops = self.session().name_command(ops, &text);
                self.circle_edit_preview(ops, cx);
            }
            Ok(_) => self.circle_edit_failed("circle-edit-not-understood", cx),
            Err(error) => {
                // Why stays in this device's log, with no credentials; the card says only that it was not reached.
                eprintln!("circle request: {}", super::without_credentials(&error));
                self.circle_edit_failed("circle-edit-no-model", cx);
            }
        }
    }

    fn circle_edit_preview(&mut self, ops: Vec<Op>, cx: &mut Context<Self>) {
        let Some((pointed, voice)) = self.circle_edit.as_ref().map(|e| (e.pointed.clone(), e.voice.is_some())) else { return };
        // Words said aloud never remove, read here or by the model: only the card's Remove, tapped.
        if !voice_may_change(voice, &ops) {
            self.circle_edit_failed(super::ipad_card::SPOKEN_REMOVE, cx);
            return;
        }
        let asked = ops.len();
        // A removal that would take something not circled with it is said, not left out quietly.
        if lasso::held_to_circle(&self.live.graph, ops.clone(), &pointed).is_err() {
            self.circle_edit_failed("circle-remove-uncircled", cx);
            return;
        }
        let ops = lasso::within_circle(&self.live.graph, ops, &pointed);
        if ops.is_empty() {
            self.circle_edit_failed(if asked > 0 { "circle-edit-outside" } else { "circle-edit-nothing" }, cx);
            return;
        }
        let mut after = self.live.graph.clone();
        after.apply(&ops);
        let changes = after.changes_from(&self.live.graph);
        if changes.is_empty() {
            self.circle_edit_failed("circle-edit-nothing", cx);
            return;
        }
        if let Some(edit) = self.circle_edit.as_mut() {
            edit.phase = EditPhase::Preview { ops, changes };
        }
        cx.notify();
    }

    fn circle_edit_failed(&mut self, why: &'static str, cx: &mut Context<Self>) {
        if let Some(edit) = self.circle_edit.as_mut() {
            edit.phase = EditPhase::Failed(why);
            edit.told = None;
        }
        cx.notify();
    }

    /// Make what the preview showed, if the request still holds: one change, one undo. The request is done with. (On
    /// this QA branch, never merged, also called by the keyboard check as its Apply button calls it.)
    pub(super) fn apply_circle_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.circle_edit.as_ref() else { return };
        let EditPhase::Preview { ops, .. } = &edit.phase else { return };
        // Words changed since, should their change not have been heard: never made from what the field no longer says.
        if asks_again(edit.made_for.as_deref(), &self.circle_request.read(cx).value()) {
            self.circle_request_asks_again(cx);
            return;
        }
        if !self.circle_edit_holds(edit) {
            self.circle_edit_failed("circle-edit-changed", cx);
            return;
        }
        let (ops, pointed, before, voice) = (ops.clone(), edit.pointed.clone(), edit.before.clone(), edit.voice.is_some());
        // Checked again under the session's lock: it may hold a change this view has not been told of yet.
        let Some(graph) = self.session().edit_if_same(&pointed, &before, &ops) else {
            self.circle_edit_failed("circle-edit-changed", cx);
            return;
        };
        // Words said and made a change are done with: no longer a sentence to add or a draft to take.
        if voice {
            self.lasso = None;
        }
        self.circle_edit = None;
        self.circle_request.update(cx, |state, cx| state.set_value("", window, cx));
        self.board_edited(graph, cx);
        // Done, as a button's work is: the card goes with the circle, and the Pencil keeps the circle tool.
        let mut ink = self.ink.borrow_mut();
        ink.clear_circles();
        ink.circling = true;
        drop(ink);
        self.ipad_card_closed(window, cx);
    }

    /// The request's phase, as the keyboard check says it (on this QA branch, never merged; the simulator only).
    #[cfg(all(target_os = "ios", target_abi = "sim"))]
    pub(super) fn qa_circle_phase(&self) -> String {
        match self.circle_edit.as_ref().map(|e| &e.phase) {
            None => "closed".into(),
            Some(EditPhase::Typing) => "typing".into(),
            Some(EditPhase::Asking) => "asking".into(),
            Some(EditPhase::Preview { .. }) => "preview".into(),
            Some(EditPhase::Failed(why)) => format!("failed:{why}"),
        }
    }

    /// What the preview up would make, and how many changes it shows (QA only, as above).
    #[cfg(all(target_os = "ios", target_abi = "sim"))]
    pub(super) fn qa_circle_preview(&self) -> Option<(Vec<Op>, usize)> {
        match &self.circle_edit.as_ref()?.phase {
            EditPhase::Preview { ops, changes } => Some((ops.clone(), changes.len())),
            _ => None,
        }
    }

    /// Whether the request up still holds, by the card's own judgement (QA only, as above).
    #[cfg(all(target_os = "ios", target_abi = "sim"))]
    pub(super) fn qa_circle_holds(&self) -> bool {
        self.circle_edit.as_ref().is_some_and(|edit| self.circle_edit_holds(edit))
    }

    /// The request as the card has it, said by its own judgements: the field, its phase and preview, whether Return
    /// acts at it, whether it holds, and each part of that, the circle now and when it opened (QA only, as above).
    #[cfg(all(target_os = "ios", target_abi = "sim"))]
    pub(super) fn qa_circle_state(&self, cx: &App) -> serde_json::Value {
        let pointed = self.ink.borrow().pointed.clone();
        let field = self.circle_request.read(cx).value().to_string();
        let Some(edit) = self.circle_edit.as_ref() else {
            return serde_json::json!({ "open": false, "field": field, "pointed_now": pointed });
        };
        let preview = self.qa_circle_preview().map(|(ops, changes)| serde_json::json!({ "ops": ops.iter().map(|op| format!("{op:?}")).collect::<Vec<_>>(), "changes": changes }));
        serde_json::json!({
            "open": true, "field": field, "phase": self.qa_circle_phase(), "preview": preview, "told": edit.told.is_some(),
            "return_acts": key_acts(&edit.phase), "holds": self.circle_edit_holds(edit), "editable": self.editable(),
            "pointed_edit": edit.pointed, "pointed_now": pointed, "pointed_same": edit.pointed == pointed,
            "meeting_same": edit.meeting == self.session().meeting(), "page_same": edit.page == self.live.page(),
            "circled_unchanged": self.live.graph.same_for(&edit.before, &edit.pointed), "voice": edit.voice.is_some(),
            "made_for": edit.made_for.is_some(), "made_for_same": !asks_again(edit.made_for.as_deref(), &field),
        })
    }

    /// The card over the board that has the keys, if any: under the wait for the last sentence or a dialog page, none.
    pub(super) fn ipad_card_up(&self) -> Option<Card> {
        let covered = self.tail_alert_up() || matches!(self.panel, Panel::Export | Panel::Import | Panel::Share | Panel::Diagnostics);
        top_card(covered, self.speaker_alert.is_some(), self.join.is_some(), self.circle_edit.is_some())
    }

    /// Escape on a card: it goes as its Cancel takes it, and only it: what is circled stays, to try again, and an
    /// answer still on its way is no one's. The board has the keys again.
    pub(super) fn escape_ipad_card(&mut self, card: Card, window: &mut Window, cx: &mut Context<Self>) {
        match card {
            Card::Speaker => self.speaker_alert = None,
            Card::Join => self.join = None,
            Card::Circle => self.close_circle_edit(window, cx),
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// A card closed by its own answer (Cancel, the dimmed screen, Apply or Done made): the board has the keys again,
    /// as after Escape, so ⌘Z and the board's other keys reach it and the field's keyboard goes. Not while another card
    /// is up, which has them now (the one-topic alert a request opened, a Merge a rename asked).
    pub(super) fn ipad_card_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if board_gets_keys(self.speaker_alert.is_some(), self.join.is_some(), self.circle_edit.is_some()) {
            window.focus(&self.focus, cx);
        }
    }

    /// Put the request away; what was typed goes with it.
    fn close_circle_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.circle_edit = None;
        self.circle_request.update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }

    /// The words for one thing a change does.
    fn change_said(change: &Change) -> String {
        match change {
            Change::Renamed { from, to } => ta!("circle-change-renamed", from = from.clone(), to = to.clone()),
            // Where it goes, when it goes under something: a note asked for over several goes under the first of them.
            Change::Added { label, under: Some(under), .. } => ta!("circle-change-added-under", label = label.clone(), under = under.clone()),
            Change::Added { label, under: None, .. } => ta!("circle-change-added", label = label.clone()),
            Change::Removed { label } => ta!("circle-change-removed", label = label.clone()),
            Change::Marked { label, mark } => ta!("circle-change-marked", label = label.clone(), mark = mark.clone()),
            Change::Unmarked { label, mark } => ta!("circle-change-unmarked", label = label.clone(), mark = mark.clone()),
            Change::Grouped { label, group } => ta!("circle-change-grouped", label = label.clone(), group = group.clone()),
            Change::Icon { label, .. } | Change::Alias { label, .. } | Change::Moved { label, .. } => ta!("circle-change-other", label = label.clone()),
        }
    }

    /// Where a request that is not read here goes, said before it is sent: the built-in model on this device only
    /// when the session runs it (`Session::local`); any service set up in Settings, 127.0.0.1 too (it may pass it
    /// on), by its host alone. None when it is read here, or there is no model to send it to.
    fn circle_edit_goes(&self, cx: &Context<Self>) -> Option<String> {
        let edit = self.circle_edit.as_ref()?;
        let text = self.circle_request.read(cx).value().trim().to_string();
        if text.is_empty() || read_here(&text, &edit.pointed) || self.needs_model || !model_may_take(edit.pointed.len()) {
            return None;
        }
        Some(if self.session().local() { t("circle-edit-goes-local").to_string() } else { ta!("circle-edit-goes-remote", host = host_of(&self.form.saved.base_url).to_string()) })
    }

    /// Whether where the words typed now would go was said for them.
    fn circle_edit_told(&self, cx: &Context<Self>) -> bool {
        let text = self.circle_request.read(cx).value().trim().to_string();
        let goes = self.circle_edit_goes(cx);
        told_for(self.circle_edit.as_ref().and_then(|e| e.told.as_ref()), &text, goes.as_deref())
    }

    pub(super) fn ipad_circle_edit_alert(&self, f: &super::ipad::Frame, cx: &mut Context<Self>) -> Option<AnyElement> {
        let goes = self.circle_edit.as_ref().filter(|e| !matches!(e.phase, EditPhase::Preview { .. })).and_then(|_| self.circle_edit_goes(cx));
        let edit = self.circle_edit.as_ref()?;
        let p = pal();
        let dark = theme::is_dark();
        let room = f.alert_room(360.0);
        let holds = self.circle_edit_holds(edit);
        let (lines, why, asking, preview): (Vec<String>, Option<&'static str>, bool, bool) = match &edit.phase {
            EditPhase::Typing => (vec![], None, false, false),
            EditPhase::Asking => (vec![], None, true, false),
            EditPhase::Preview { changes, .. } => (changes.iter().map(Self::change_said).collect(), (!holds).then_some("circle-edit-changed"), false, true),
            EditPhase::Failed(why) => (vec![], Some(*why), false, false),
        };
        let answer = |id: &'static str, text: &'static str, color: u32, bold: bool| {
            div().id(id).flex_1().h(px(44.)).flex().items_center().justify_center().text_size(px(16.)).text_color(rgb(color)).when(bold, |d| d.font_weight(FontWeight::SEMIBOLD)).cursor_pointer().active(|d| d.bg(ipad_dialogs::well())).child(text)
        };
        // Once where it goes has been said for these words, the button sends it there.
        let told = self.circle_edit_told(cx);
        let go = if preview { t("circle-edit-apply") } else if told { t("circle-edit-send-model") } else { t("circle-edit-send") };
        let enabled = !asking && (!preview || holds);
        let card = div()
            .id("circle-edit")
            .occlude()
            .w(px(room.width))
            .max_h(px(room.height))
            .flex()
            .flex_col()
            .rounded(px(16.))
            .overflow_hidden()
            .bg(if dark { rgb(0x2c_2c_2e).into() } else { gpui_kit::Hsla::from(rgb(p.surface)) })
            .shadow(vec![BoxShadow { color: shade(if dark { 0.6 } else { 0.25 }), offset: point(px(0.), px(18.)), blur_radius: px(50.), spread_radius: px(0.), inset: false }])
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("circle-edit-words")
                    .flex_shrink_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .px(px(18.))
                    .pt(px(18.))
                    .pb(px(14.))
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(ta!("ipad-circled", n = edit.pointed.len())))
                    .child(div().w_full().min_h(px(36.)).px(px(8.)).flex().items_center().rounded(px(8.)).bg(ipad_dialogs::well()).child(div().flex_1().min_w_0().child(crate::scribble::field(&self.circle_request, Input::new(&self.circle_request).appearance(false)))))
                    // Not one of the common changes: where it will go, before Preview sends it.
                    .when_some(goes, |d, goes| d.child(div().text_size(px(12.5)).line_height(gpui_kit::relative(1.35)).text_color(rgb(if told { p.warning } else { p.muted })).child(goes)))
                    .when(asking, |d| d.child(div().text_size(px(13.)).text_color(rgb(p.muted)).child(t("circle-edit-asking"))))
                    .when(preview, |d| d.child(div().text_size(px(12.5)).text_color(rgb(p.muted)).child(t("circle-edit-preview"))))
                    .children(lines.into_iter().map(|line| div().text_size(px(14.)).text_color(rgb(p.text)).child(line)))
                    .when_some(why, |d, why| d.child(div().text_size(px(13.)).text_color(rgb(p.warning)).child(t(why)))),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .child(answer("circle-edit-cancel", t("cancel"), p.accent, false).on_click(cx.listener(|this, _, window, cx| {
                        this.close_circle_edit(window, cx);
                        this.ipad_card_closed(window, cx);
                    })))
                    .child(div().w(px(1.)).bg(rgb(p.line)))
                    .child(answer("circle-edit-go", go, p.accent, true).when(!enabled, |d| d.opacity(0.35)).when(enabled, |d| {
                        d.on_click(cx.listener(move |this, _, window, cx| {
                            if preview {
                                this.apply_circle_edit(window, cx);
                            } else {
                                this.send_circle_edit(Press::Button, window, cx);
                            }
                        }))
                    })),
            );
        Some(
            div()
                .id("circle-edit-veil")
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .pt(px(room.top))
                .pb(px(room.bottom))
                .px(px(room.side))
                .flex()
                .items_center()
                .justify_center()
                .bg(shade(if dark { 0.45 } else { 0.2 }))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_circle_edit(window, cx);
                    this.ipad_card_closed(window, cx);
                }))
                .child(card)
                .into_any_element(),
        )
    }
}

fn shade(a: f32) -> gpui_kit::Hsla {
    let mut c: gpui_kit::Hsla = rgb(0).into();
    c.a = a;
    c
}

/// Whether a line of the meeting takes what is circled with it: on the desktop, the way to point at things, but not
/// while it is being edited there (a request typed over it, or one topic named), when someone talking must not take
/// it away mid-edit; on the iPad never, where the circle belongs to its card.
pub(crate) fn line_takes_circle(ipad: bool, editing: bool) -> bool {
    !ipad && !editing
}

/// What the desktop offers over its circle, in a small bar above the tools.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DeskOffer {
    /// Nothing: no circle, a board that cannot change, or a request or one topic already open over it.
    None,
    /// One topic (or a rename, for one thing of its own) and a typed request, each previewed before it is made.
    Edit,
    /// More were circled than a line points at, and the earliest were let go ([`keep_circled`]): editing the rest
    /// would act on part of what was meant, so it is not offered, and the bar says so.
    TooMany,
}

/// What the desktop's bar offers: `circled` kept, `cut` let go past eight, on a board that can change and is being
/// circled (`editable`), with no card up (`card_up`).
pub(crate) fn desk_offer(editable: bool, circled: usize, cut: usize, card_up: bool) -> DeskOffer {
    match (editable && circled > 0 && !card_up, cut > 0) {
        (false, _) => DeskOffer::None,
        (true, true) => DeskOffer::TooMany,
        (true, false) => DeskOffer::Edit,
    }
}

/// Whether a request typed over a circle is read here, with no model: one topic, a rename, what the card's buttons
/// do, or one not plain enough to do, which is said and sent nowhere (`lasso::request`, as `send_circle_edit` reads
/// it). Anything else goes to the board model, which is said first.
pub(crate) fn read_here(text: &str, pointed: &[String]) -> bool {
    !matches!(lasso::request(text, pointed), Request::Model)
}

/// The host a remote board model is reached at, from its base URL, to say where a request goes.
pub(crate) fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.rsplit_once('@').map_or(host, |(_, host)| host)
}

/// What the model may be asked about at once: as many things as a line can point at (`graph::MAX_POINTED`).
pub(crate) fn model_may_take(circled: usize) -> bool {
    circled <= alcyo_board::graph::MAX_POINTED
}

/// What a closed circle keeps of what it took in, in the order taken: on the desktop, where the next line points at
/// it, the latest eight; on the iPad, where the card acts on it, all of it. How many were let go.
pub(crate) fn keep_circled(pointed: &mut Vec<String>, ipad: bool) -> usize {
    if ipad {
        return 0;
    }
    let over = pointed.len().saturating_sub(alcyo_board::graph::MAX_POINTED);
    pointed.drain(..over);
    over
}

/// Whether a new stroke of the circle starts afresh, what was circled let go: on the iPad, one circle at a time with its
/// card, unless Add to selection was tapped, when the next circle adds to it. On the desktop circles always add up.
pub(crate) fn circle_starts_afresh(ipad: bool, adding: bool) -> bool {
    ipad && !adding
}

/// A closed circle takes in `inside` (what has its middle in it, in board order): each not taken already, after what
/// was. True when the circle is kept: always, but when adding to a selection, where one that took in nothing new
/// (drawn round nothing, or round only what was taken) leaves the selection and its circles just as they were.
pub(crate) fn take_in(pointed: &mut Vec<String>, inside: impl IntoIterator<Item = String>, adding: bool) -> bool {
    let before = pointed.len();
    for id in inside {
        if !pointed.contains(&id) {
            pointed.push(id);
        }
    }
    !adding || pointed.len() > before
}

/// Whether Add to selection may be tapped: not while speech for the circle is arriving or its command being done
/// (`command_busy`), nor while a request or a topic's name is typed over it (`typing`). What it acts on stays put.
pub(crate) fn may_add(command_busy: bool, typing: bool) -> bool {
    !command_busy && !typing
}

#[cfg(test)]
mod tests {
    use super::{asks_again, circle_starts_afresh, desk_offer, hears_voice, host_of, keep_circled, may_add, take_in, line_takes_circle, model_may_take, read_here, still_holds, voice_hears_draft, voice_may_change, voice_takes, DeskOffer, VoiceTake};

    /// A change of the circle's field that leaves its words as they were, to the letter (the iPad's Return, a line
    /// break the field drops after its Enter), keeps what was made for them; any change, a space, a letter, a word
    /// changed back but made for nothing yet, asks again; and with nothing made, so does any change.
    #[test]
    fn only_words_changed_ask_the_circle_request_again() {
        let made = Some("改名为示例名单");
        assert!(!asks_again(made, "改名为示例名单"), "the same words");
        assert!(asks_again(made, "改名为示例名单 "), "a space after");
        assert!(asks_again(made, " 改名为示例名单"), "a space before");
        assert!(asks_again(made, "改名为示例 名单"), "a space within");
        assert!(asks_again(made, "改名为示例名册"), "a letter changed");
        assert!(asks_again(made, "改名为示例名"), "one taken away");
        assert!(asks_again(made, ""), "emptied");
        assert!(asks_again(None, "改名为示例名单"), "nothing made for any words yet");
        assert!(asks_again(None, ""));
        assert!(!asks_again(Some(""), ""));
    }

    /// A note asked for over five circled goes under the first of them (pointed.first()); the preview says under
    /// which, with what it says, however long. Something added under nothing reads as before.
    #[test]
    fn a_preview_says_where_an_addition_goes() {
        use alcyo_board::graph::{Change, Kind};
        let said = |change: &Change| super::Workbench::change_said(change);
        let under = said(&Change::Added { kind: Kind::Note, label: "周五前完成".into(), under: Some("登录与注册".into()) });
        assert!(under.contains("周五前完成") && under.contains("登录与注册"), "{under}");
        let plain = said(&Change::Added { kind: Kind::Note, label: "周五前完成".into(), under: None });
        assert_eq!(plain, crate::ta!("circle-change-added", label = "周五前完成".to_string()), "no under: as before");
        assert_ne!(under, plain);
        // Long words are said whole: the preview's list scrolls (circle-edit-words), nothing is cut here.
        let long = "很长的备注".repeat(60);
        let line = said(&Change::Added { kind: Kind::Note, label: long.clone(), under: Some("登录与注册".into()) });
        assert!(line.contains(&long) && line.contains("登录与注册"));
    }

    /// A request whose words were said never shows or makes a removal, alone or with anything else; typed, it may.
    #[test]
    fn words_said_never_remove_even_typed_over() {
        use alcyo_board::graph::{Op, Ref};
        let remove = Op::D(Ref::Id("n1".into()));
        let rename = Op::R(Ref::Id("n1".into()), "Getting ready".into());
        assert!(!voice_may_change(true, &[remove.clone()]));
        assert!(!voice_may_change(true, &[rename.clone(), remove.clone()]));
        assert!(voice_may_change(true, &[rename.clone()]));
        assert!(voice_may_change(false, &[remove]));
    }

    /// A line of the meeting, heard or typed beside the transcript, never takes the iPad's circle: the card keeps it
    /// while someone talks. On the desktop a line still points at what is circled.
    #[test]
    fn a_meeting_line_leaves_the_ipads_circle_alone() {
        assert!(!line_takes_circle(true, false));
        assert!(!line_takes_circle(true, true));
        assert!(line_takes_circle(false, false));
    }

    /// On the desktop, a line said or typed while a request or one topic is open over the circle points at nothing
    /// and leaves the circle to the edit; once it is closed, the next line takes the circle as before.
    #[test]
    fn a_desktop_edit_keeps_its_circle_from_the_meeting() {
        assert!(!line_takes_circle(false, true));
        assert!(line_takes_circle(false, false));
    }

    /// The desktop's bar over a circle: editing offered for up to eight circled, and never over what is left of more,
    /// whose earliest were let go; nothing with no circle, on a board that cannot change, or under an open card.
    #[test]
    fn the_desktop_never_edits_what_is_left_of_more_than_eight() {
        let mut eleven: Vec<String> = (1..=11).map(|i| format!("n{i}")).collect();
        let cut = keep_circled(&mut eleven, false);
        assert_eq!(eleven.len(), 8);
        assert_eq!(desk_offer(true, eleven.len(), cut, false), DeskOffer::TooMany, "eight of eleven are not made one topic");
        let mut eight: Vec<String> = (1..=8).map(|i| format!("n{i}")).collect();
        let cut = keep_circled(&mut eight, false);
        assert_eq!(desk_offer(true, eight.len(), cut, false), DeskOffer::Edit);
        assert_eq!(desk_offer(true, 1, 0, false), DeskOffer::Edit, "one thing: renamed");
        assert_eq!(desk_offer(true, 0, 0, false), DeskOffer::None);
        assert_eq!(desk_offer(false, 2, 0, false), DeskOffer::None, "read only, a replay, or not circling");
        assert_eq!(desk_offer(true, 2, 0, true), DeskOffer::None, "a card is up already");
        assert_eq!(desk_offer(true, 8, 3, true), DeskOffer::None);
    }

    /// What is typed is read here when it is one of the common changes; only the rest goes to the model, and where
    /// it goes is said by its host alone (no path, no key, no user).
    #[test]
    fn common_changes_are_read_here_and_the_rest_says_where_it_goes() {
        let one = ["n2".to_string()];
        for here in ["合为一个主题「出门准备」", "改名为「出门准备」", "备注：周五前完成", "高亮", "分组", "删掉", "rename to “Getting ready”", "note: due Friday"] {
            assert!(read_here(here, &one), "{here}");
        }
        assert!(!read_here("link these to Lunch", &one));
        // Said not to: read here, said, never sent to a model (f71f61f's iPad, 2026-12-19).
        for not in ["请不要把这些内容删除", "不要把它们合为一个主题", "don't make it one topic"] {
            assert!(read_here(not, &one), "{not}");
        }
        assert_eq!(host_of("https://api.example.com/v1/chat"), "api.example.com");
        assert_eq!(host_of("http://user:secret@10.0.0.5:8080/v1"), "10.0.0.5:8080");
        assert_eq!(host_of("api.example.com"), "api.example.com");
        // A service set up on this machine may pass it on: said by its host as any other.
        assert_eq!(host_of("http://127.0.0.1:8080/v1/chat/completions"), "127.0.0.1:8080");
    }

    /// A topic and ten notes circled at once on the iPad (QA, 3cc2c43): all eleven stay circled for the card, none
    /// dropped; the model is not asked about them, and nothing is cut to make it fit. On the desktop, where the
    /// next line points at what is circled, the latest eight as before.
    #[test]
    fn a_circle_on_the_ipad_keeps_all_it_took_in() {
        let eleven: Vec<String> = (1..=11).map(|i| format!("n{i}")).collect();
        let mut ipad = eleven.clone();
        assert_eq!(keep_circled(&mut ipad, true), 0);
        assert_eq!(ipad, eleven);
        assert!(!model_may_take(ipad.len()));
        let mut desktop = eleven.clone();
        assert_eq!(keep_circled(&mut desktop, false), 3, "three let go, and said so");
        assert_eq!(desktop, eleven[3..].to_vec());
        assert!(model_may_take(desktop.len()) && model_may_take(1) && !model_may_take(9));
    }

    /// Everything the card does locally takes all eleven: made one topic, highlighted, and removed only with all
    /// under them circled, each as one change.
    #[test]
    fn eleven_circled_are_all_acted_on() {
        let mut g = Graph::default();
        let notes: String = (1..=10).map(|i| format!("\nK n1 「备注{i}」")).collect();
        g.apply(&parse_ops(&format!("T 「出行」{notes}\nT 「午餐」")));
        let circled: Vec<String> = (1..=11).map(|i| format!("n{i}")).collect();
        assert!(g.own_roots(&circled).is_ok_and(|r| r == ["n1"]), "the title with its ten notes: one of its own");
        let marks: Vec<_> = circled.iter().map(|id| alcyo_board::graph::Op::M(alcyo_board::graph::Ref::Id(id.clone()), "高亮".into(), None)).collect();
        assert_eq!(alcyo_agent::lasso::held_to_circle(&g, marks.clone(), &circled).map(|o| o.len()), Ok(11));
        let remove = vec![alcyo_board::graph::Op::D(alcyo_board::graph::Ref::Id("n1".into()))];
        assert!(alcyo_agent::lasso::held_to_circle(&g, remove.clone(), &circled).is_ok(), "all under it circled");
        assert_eq!(alcyo_agent::lasso::held_to_circle(&g, remove, &circled[..8]), Err(3), "the eight a cut would have kept");
    }
    use alcyo_board::graph::{parse_ops, Graph};

    /// A request holds only for its own meeting, page and circle, and only while what it circled is as it was: a reply
    /// that comes after any of these changed does nothing.
    #[test]
    fn a_request_holds_only_while_nothing_it_was_made_over_changed() {
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「发布」\nL 「发布」 「登录页」\nL 「发布」 「旧接口」"));
        let circle = vec!["n2".to_string()];
        let holds = |meeting: u64, page: usize, pointed: &[String], graph: &Graph| still_holds(1, 0, &circle, &board, meeting, page, pointed, graph);
        assert!(holds(1, 0, &circle, &board));
        let mut elsewhere = board.clone();
        elsewhere.apply(&parse_ops("M n3 星标\nT 「另一件事」"));
        assert!(holds(1, 0, &circle, &elsewhere), "what changed is not what was circled");
        assert!(!holds(2, 0, &circle, &board), "another meeting");
        assert!(!holds(1, 1, &circle, &board), "another page");
        assert!(!holds(1, 0, &["n3".to_string()], &board), "another circle");
        let mut renamed = board.clone();
        renamed.apply(&parse_ops("R n2 「登录」"));
        assert!(!holds(1, 0, &circle, &renamed), "what was circled changed");
        let mut gone = board.clone();
        gone.apply(&parse_ops("D n2"));
        assert!(!holds(1, 0, &circle, &gone), "what was circled went");
    }

    /// Speech over a circle is a command only once asked for, and only for that very circle: drawn again over the
    /// same things, or on another page, it is the meeting's again.
    #[test]
    fn speech_is_a_command_only_for_the_circle_it_was_chosen_for() {
        let circle = vec!["n2".to_string()];
        assert!(!hears_voice(None, (3, 0), &circle), "by default what is said is the meeting's");
        assert!(hears_voice(Some((3, 0)), (3, 0), &circle));
        assert!(!hears_voice(Some((3, 0)), (4, 0), &circle), "cleared and circled again, the same ids");
        assert!(!hears_voice(Some((3, 0)), (3, 1), &circle), "another page");
        assert!(!hears_voice(Some((3, 0)), (3, 0), &[]), "nothing circled");
    }

    /// latearm38, on the meeting's clock from 0: said 0 to 3.936 s, Voice tapped at 7 s, then 11.288 to 15.04 s and
    /// 21.798 to 23.518 s. Only the second is the command; the first, said before, and the third, after it, are the
    /// meeting's, and Voice is off after it.
    #[test]
    fn voice_takes_the_next_stretch_of_speech_after_the_tap_and_no_more() {
        let armed = VoiceTake::Armed { at: 7_000, before: None };
        let (first, take) = voice_takes(armed, 1, 10, 0, Some([0, 3_936]));
        assert!(!first, "said before the tap");
        assert!(take.armed(), "still waiting");
        let (second, take) = voice_takes(take, 1, 11, 1, Some([11_288, 15_040]));
        assert!(second);
        assert!(!take.armed(), "off once it has its command");
        let (third, take) = voice_takes(take, 1, 12, 2, Some([21_798, 23_518]));
        assert!(!third, "the next sentence is the meeting's");
        assert_eq!(take, VoiceTake::Done);
        assert!(!voice_takes(take, 1, 13, 3, Some([30_000, 31_000])).0, "and the ones after");
    }

    /// The command's other speakers' slices are the command's, however late they come (listening stopped between):
    /// told by their stretch of speech, not by when. Not another stretch or meeting's. Said wholly before the tap, even a
    /// quarter second just before it, never; nor a slice of a stretch begun before it. Begun a moment before, as the
    /// detector's start may be, and going on after, it is; with no clock to place it by, the first sentence is; never
    /// tapped, none.
    #[test]
    fn voice_takes_a_commands_slices_and_nothing_said_before() {
        let armed = VoiceTake::Armed { at: 7_000, before: None };
        let (_, took) = voice_takes(armed, 1, 20, 4, Some([8_000, 8_310]));
        let (slice, after) = voice_takes(took, 1, 20, 4, Some([8_520, 12_928]));
        assert!(slice, "the next speaker's slice, come after listening stopped");
        assert_eq!(after, took);
        assert!(!voice_takes(took, 1, 21, 4, Some([8_520, 12_928])).0, "the same utterance's number on another listening or ear");
        assert!(!voice_takes(took, 2, 20, 4, Some([8_520, 12_928])).0, "another meeting's");
        assert!(!voice_takes(armed, 1, 30, 0, Some([6_760, 6_990])).0, "a quarter second, ended before the tap");
        assert!(!voice_takes(armed, 1, 30, 0, Some([2_000, 7_500])).0, "begun before the tap, ending after");
        let (_, waiting) = voice_takes(armed, 1, 30, 0, Some([6_500, 6_990]));
        assert!(!voice_takes(waiting, 1, 30, 0, Some([7_300, 9_000])).0, "the later slice of speech begun before the tap");
        assert!(voice_takes(waiting, 1, 31, 1, Some([7_300, 9_000])).0, "the next stretch is the command");
        assert!(voice_takes(armed, 1, 30, 0, Some([6_800, 7_800])).0, "begun a moment before, the detector's lead");
        assert!(voice_takes(armed, 1, 30, 0, None).0, "nothing to place it by");
        assert!(!voice_takes(VoiceTake::Off, 1, 30, 0, Some([9_000, 10_000])).0, "never tapped");
    }

    /// A draft is the command's only when its speech began after the tap, or it is the taken stretch's late one: one of
    /// speech begun before, coming late, is the meeting's draft, not a command starting.
    #[test]
    fn a_late_draft_of_speech_before_the_tap_is_no_command() {
        let armed = VoiceTake::Armed { at: 7_000, before: None };
        assert!(!voice_hears_draft(armed, 0, Some(0)));
        assert!(voice_hears_draft(armed, 1, Some(11_288)));
        assert!(voice_hears_draft(armed, 1, None));
        let took = VoiceTake::Took { meeting: 1, speech: 11, utterance: 1 };
        assert!(voice_hears_draft(took, 1, Some(11_288)), "the command's own, kept from the transcript");
        assert!(!voice_hears_draft(took, 2, Some(21_798)));
        assert!(!voice_hears_draft(VoiceTake::Done, 2, Some(21_798)));
        assert!(!voice_hears_draft(VoiceTake::Off, 2, Some(21_798)));
    }

    /// Every phrase the request and its preview use is said.
    /// Seen: where it goes was said, the words changed or it failed, and the card said Preview with no place on it
    /// yet a tap sent it; and Return over a preview asked again. Only Send, tapped, with the place said for these
    /// words, sends; Return never does, and never applies.
    #[test]
    fn only_send_tapped_after_its_place_was_said_for_these_words_asks_the_model() {
        use super::{key_acts, model_step, told_for, EditPhase, ModelStep, Press};
        // Where it goes is said first, by either; then Send sends, Return holds, pressed as often as it is. (Nowhere
        // known to go is said to be so before this, and nothing is asked: `send_circle_edit`.)
        assert_eq!(model_step(Press::Key, false), ModelStep::Tell);
        assert_eq!(model_step(Press::Button, false), ModelStep::Tell);
        assert_eq!(model_step(Press::Key, true), ModelStep::Hold);
        assert_eq!(model_step(Press::Button, true), ModelStep::Send);
        // Told is for the words and the place it was said for.
        let told = ("把这些连起来".to_string(), "llm.example".to_string());
        assert!(told_for(Some(&told), "把这些连起来", Some("llm.example")));
        assert!(!told_for(Some(&told), "把这些连起来吧", Some("llm.example")), "the words changed");
        assert!(!told_for(Some(&told), "把这些连起来", Some("other.example")), "the place changed");
        assert!(!told_for(Some(&told), "把这些连起来", None));
        assert!(!told_for(None, "把这些连起来", Some("llm.example")), "after a failure, asked again");
        // The model failed: the card's button says where it goes again before anything is sent.
        assert_eq!(model_step(Press::Button, told_for(None, "把这些连起来", Some("llm.example"))), ModelStep::Tell);
        // Return: a preview is applied only by Apply, and a question asked is waited for.
        assert!(key_acts(&EditPhase::Typing));
        assert!(key_acts(&EditPhase::Failed("circle-edit-no-model")));
        assert!(!key_acts(&EditPhase::Asking));
        assert!(!key_acts(&EditPhase::Preview { ops: vec![], changes: vec![] }));
    }

    /// Seen: Escape on the circle's card gave the board the keys and left the card up; again, it cleared the circle
    /// under it. The topmost card is the one Escape closes, and none while the wait for the last sentence or a dialog
    /// page is over them.
    #[test]
    fn escape_closes_the_topmost_card_and_nothing_under_a_cover() {
        use super::{top_card, Card};
        assert_eq!(top_card(false, false, false, true), Some(Card::Circle));
        assert_eq!(top_card(false, false, true, true), Some(Card::Join), "naming one topic is over the request");
        assert_eq!(top_card(false, true, true, true), Some(Card::Speaker));
        assert_eq!(top_card(true, false, false, true), None, "under the wait or a dialog page");
        assert_eq!(top_card(false, false, false, false), None, "no card: the board's own Escape");
    }

    /// Seen with aff9ac6: a note applied, Ctrl+Z did nothing until the board was tapped, the request's field still
    /// holding the keys. A card closed by its answer (Apply, Cancel, Done, the dimmed screen) gives them back to the
    /// board, as Escape does; not when its answer opened another card, which keeps them (the one-topic alert a request
    /// opens, a Merge a rename asks), nor when it stayed up (a change refused).
    #[test]
    fn a_card_closed_by_its_answer_gives_the_board_the_keys_unless_another_is_up() {
        use super::board_gets_keys;
        assert!(board_gets_keys(false, false, false), "closed, nothing left");
        assert!(!board_gets_keys(false, true, false), "the request made one topic: its alert");
        assert!(!board_gets_keys(true, false, false), "a rename asks to merge");
        assert!(!board_gets_keys(false, false, true), "the request still up, its change refused");
        assert!(!board_gets_keys(false, true, true));
    }

    /// The iPad's whole board of nine, 1, 2, 3 and 7 to be made one topic, 4 to 6 between them and the card over 7: circled
    /// 1 to 3, Add to selection, then 7 alone. Each step as `Ink` takes it: a stroke begun (`circle_starts_afresh`), a
    /// circle closed (`take_in`); `adding` goes when a circle closes, or is cancelled, and the card is back.
    #[test]
    fn add_to_selection_adds_the_next_circle_and_only_it() {
        struct Board {
            pointed: Vec<String>,
            loops: usize,
            adding: bool,
        }
        impl Board {
            fn down(&mut self) {
                if circle_starts_afresh(true, self.adding) {
                    self.pointed.clear();
                    self.loops = 0;
                }
            }
            fn circle(&mut self, inside: &[&str]) {
                self.down();
                let adding = std::mem::take(&mut self.adding);
                if take_in(&mut self.pointed, inside.iter().map(|s| s.to_string()), adding) {
                    self.loops += 1;
                }
            }
            fn ids(&self) -> Vec<&str> {
                self.pointed.iter().map(String::as_str).collect()
            }
        }
        let mut b = Board { pointed: vec![], loops: 0, adding: false };
        b.circle(&["n1", "n2", "n3"]);
        assert_eq!((b.ids(), b.loops), (vec!["n1", "n2", "n3"], 1));
        b.adding = true;
        b.circle(&["n7"]);
        assert_eq!((b.ids(), b.loops, b.adding), (vec!["n1", "n2", "n3", "n7"], 2, false), "added, the card back with four");
        // Round what is taken and one more: that one only, once.
        b.adding = true;
        b.circle(&["n3", "n7", "n8"]);
        assert_eq!((b.ids(), b.loops), (vec!["n1", "n2", "n3", "n7", "n8"], 3));
        // Round nothing, or only what is taken: the selection and its circles as they were, the card back.
        for inside in [&[][..], &["n1", "n8"][..]] {
            b.adding = true;
            b.circle(inside);
            assert_eq!((b.ids(), b.loops, b.adding), (vec!["n1", "n2", "n3", "n7", "n8"], 3, false), "{inside:?}");
        }
        // A stroke taken over by two fingers (`drop_stroke`) closes nothing: still adding, nothing lost; Cancel goes back.
        b.adding = true;
        b.down();
        assert_eq!((b.ids().len(), b.loops, b.adding), (5, 3, true));
        b.adding = false;
        assert_eq!((b.ids().len(), b.loops), (5, 3), "cancelled: the card back as it was");
        // Without Add to selection a new circle replaces, as before.
        b.circle(&["n5"]);
        assert_eq!((b.ids(), b.loops), (vec!["n5"], 1));
        b.circle(&[]);
        assert_eq!((b.ids(), b.loops), (Vec::<&str>::new(), 1), "a new empty circle on the iPad, as before");
        // The desktop: circles add up as before, Add to selection or not.
        assert!(!circle_starts_afresh(false, false) && !circle_starts_afresh(false, true));
        let mut desk = vec!["a".to_string()];
        assert!(take_in(&mut desk, ["a".to_string(), "b".to_string()], false));
        assert!(take_in(&mut desk, Vec::<String>::new(), false), "kept, round nothing, as before");
        assert_eq!(desk, ["a", "b"]);
    }

    /// Add to selection waits for speech being heard or done over the circle and for a request or name being typed:
    /// it never changes what they act on under them.
    #[test]
    fn add_to_selection_waits_for_speech_and_typing() {
        assert!(may_add(false, false));
        assert!(!may_add(true, false), "a command arriving or being done");
        assert!(!may_add(false, true), "a request or one topic's name typed");
        assert!(!may_add(true, true));
    }

    #[test]
    fn every_phrase_is_said() {
        for key in [
            "circle-edit-placeholder", "circle-edit-open", "circle-edit-send", "circle-edit-apply", "circle-edit-asking", "circle-edit-preview", "circle-edit-changed", "circle-edit-use-button",
            "circle-edit-not-understood", "circle-edit-no-model", "circle-edit-nothing", "circle-edit-outside", "circle-edit-rename-one", "ipad-circle-voice", "ipad-rename", "ipad-circle-things", "join-unsupported",
            "ipad-circle-add", "ipad-circle-adding", "circle-desk-too-many", "ipad-join",
        ] {
            assert_ne!(crate::i18n::t(key), key, "{key}");
        }
    }
}
