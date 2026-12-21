//! Scribble: on the iPad, writing in a text field with the Apple Pencil types what is written, as it does in the
//! system's own fields.
//!
//! The system finds its own text fields by itself. Ours are drawn by GPUI in one Metal view, so the view carries a
//! `UIIndirectScribbleInteraction` whose delegate tells UIKit where the fields are (scribble_registry.rs, filled
//! as each field is drawn), focuses the one written into, and hands UIKit the view GPUI already types through
//! (gpui-pre-ios's hidden `UITextInput` responder). UIKit then puts the recognized text in through `UITextInput`,
//! as the keyboard and its input methods do: marked text and replaced ranges included, so Chinese works too.
//!
//! The board leaves a Pencil stroke that starts on a field to Scribble (`claims`). With Scribble turned off in
//! Settings › Apple Pencil, UIKit asks nothing and `claims` is false, so everything is as without it. Fingers are
//! never involved: Scribble is the Pencil's.
//!
//! Elsewhere than on the iPad the fields are drawn as they are and nothing is registered.

use std::cell::RefCell;

use std::rc::Rc;

use gpui_kit::base::input::{InputBaseState, InputModeKind};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{canvas, AnyElement, AnyWindowHandle, App, Bounds, Entity, Hitbox, HitboxBehavior, IntoElement, ParentElement, Pixels, Point, Styled, Window};

#[path = "scribble_registry.rs"]
#[allow(dead_code)]
mod registry;
use registry::{Element, Rect, Registry};

/// Focuses a field for writing that starts at a point; false when the field has gone.
type Focus = Rc<dyn Fn((f32, f32), &mut Window, &mut App) -> bool>;

/// What the app keeps of a field, beside where it is.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
struct Field {
    window: AnyWindowHandle,
    /// Its hitbox in the frame it was drawn in, to tell whether something covers it.
    hitbox: Hitbox,
    focus: Focus,
    /// The person can type into it: neither disabled, read-only nor masked.
    typing: bool,
}

impl Field {
    /// Whether the field is the one on top at `probe`, in the frame drawn last.
    fn visible(&self, probe: (f32, f32), window: &Window) -> bool {
        self.window == window.window_handle() && self.hitbox.is_hovered_at(point(probe), window)
    }
}

thread_local! {
    static FIELDS: RefCell<Registry<Field>> = RefCell::new(Registry::default());
    /// QA only: the fields last logged as focused, to log only as that changes.
    static FOCUS_SAID: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

fn point((x, y): (f32, f32)) -> Point<Pixels> {
    gpui_kit::point(gpui_kit::px(x), gpui_kit::px(y))
}

fn rect(bounds: Bounds<Pixels>) -> Rect {
    Rect::new(f32::from(bounds.origin.x), f32::from(bounds.origin.y), f32::from(bounds.size.width), f32::from(bounds.size.height))
}

/// How the registering wrapper is laid out, so the field inside lays out as it would alone.
#[derive(Clone, Copy)]
enum Fill {
    /// An `Input`: the width it is given, its own height.
    Width,
    /// A `Textarea`: all the room it is given.
    Both,
    /// A label: its own size.
    Own,
}

/// A text field (an `Input`, drawn as `element`) that takes Pencil handwriting. Every one-line field the iPad
/// shows goes through here.
pub fn field<M: InputModeKind>(state: &Entity<InputBaseState<M>>, element: impl IntoElement) -> AnyElement {
    if !cfg!(target_os = "ios") {
        return element.into_any_element();
    }
    tracked(state, None, element.into_any_element(), Fill::Width)
}

/// A text area (a `Textarea`, drawn as `element`) that takes Pencil handwriting, filling the room it is given.
pub fn area<M: InputModeKind>(state: &Entity<InputBaseState<M>>, element: impl IntoElement) -> AnyElement {
    if !cfg!(target_os = "ios") {
        return element.into_any_element();
    }
    tracked(state, None, element.into_any_element(), Fill::Both)
}

/// What stands for a field until it is tapped (the meeting's name, say), written into as the field it opens:
/// `open` does what a tap does, and the writing goes into `state` then. UIKit waits for a pause in the writing
/// before focusing it, as the label changes into the field.
pub fn label<M: InputModeKind>(state: &Entity<InputBaseState<M>>, child: impl IntoElement, open: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    if !cfg!(target_os = "ios") {
        return child.into_any_element();
    }
    tracked(state, Some(Rc::new(open)), child.into_any_element(), Fill::Own)
}

/// `child`, laid out as it would be alone, with an invisible canvas behind it the size of it that registers
/// where it is as it is drawn. Behind, so that the field's own hitboxes stay over it and take its touches.
fn tracked<M: InputModeKind>(state: &Entity<InputBaseState<M>>, open: Option<Rc<dyn Fn(&mut Window, &mut App)>>, child: AnyElement, fill: Fill) -> AnyElement {
    // The number a field goes by with UIKit: its state's, the same from frame to frame.
    let key = state.entity_id().as_u64();
    let input = state.downgrade();
    let delay_focus = open.is_some();
    gpui_kit::div()
        .relative()
        .map(|d| match fill {
            Fill::Width => d.w_full(),
            Fill::Both => d.size_full(),
            Fill::Own => d.flex().min_w_0(),
        })
        .child(
            canvas(
                move |bounds, window, cx| {
                    let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                    // What can be seen of it: a list scrolled part of the way past it hides the rest.
                    let frame = rect(bounds).intersect(&rect(window.content_mask().bounds));
                    let focused = input.upgrade().is_some_and(|input| gpui_kit::Focusable::focus_handle(input.read(cx), cx).is_focused(window));
                    let typing = input.upgrade().is_some_and(|input| {
                        let shown = input.read(cx).presentation();
                        shown.is_editable() && !shown.is_masked()
                    });
                    let focus: Focus = Rc::new(move |at, window, cx| match input.upgrade() {
                        Some(input) => focus_at(&input, open.as_deref(), at, window, cx),
                        None => false,
                    });
                    if crate::platform::keyboard_log::on() {
                        // QA only: a field's focus as it changes, never each frame.
                        let was = FOCUS_SAID.with_borrow(|said| said.contains(&key));
                        if was != focused {
                            FOCUS_SAID.with_borrow_mut(|said| if focused { said.push(key) } else { said.retain(|k| *k != key) });
                            crate::platform::keyboard_log::said(|| format!("field: key={key} focused={focused} typing={typing} delay_focus={delay_focus} frame={}", crate::platform::keyboard_log::rect(frame.x.into(), frame.y.into(), frame.w.into(), frame.h.into())));
                        }
                    }
                    let field = Field { window: window.window_handle(), hitbox, focus, typing };
                    FIELDS.with_borrow_mut(|fields| fields.register(key, frame, focused, delay_focus, field));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .child(child)
        .into_any_element()
}

/// Whether a Pencil stroke starting at `at` is handwriting for a field rather than a mark on the board: it starts
/// on a field that nothing covers, or just outside it, or near the field being written into. False when Scribble
/// is off, and away from the iPad. Ask it while a Pencil touch is delivered.
pub fn claims(at: Point<Pixels>, window: &Window) -> bool {
    if !crate::platform::scribble_expected() {
        return false;
    }
    let at = (f32::from(at.x), f32::from(at.y));
    FIELDS.with_borrow(|fields| fields.at(at, |e: &Element<Field>, probe| e.data.visible(probe, window)).is_some())
}

/// The focused field, where nothing covers its middle in the frame drawn last and the person can type into it: its
/// number and where it is (x, y, width, height, as far as it is visible), for the keyboard's stand-in
/// (platform.rs's KeyboardWatch). A field not drawn in that frame is covered: its hitbox is not there.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub(crate) fn typing_field(window: &Window) -> Option<(u64, (f32, f32, f32, f32))> {
    FIELDS.with_borrow(|fields| {
        let key = fields.focused()?;
        let field = fields.get(key)?;
        let Rect { x, y, w, h } = field.frame;
        (field.data.typing && field.data.visible(field.frame.center(), window)).then_some((key, (x, y, w, h)))
    })
}

/// QA only: what `typing_field` sees, for the keyboard log: the focused field's number, frame, whether it can be typed
/// into, delays its focus, and is the one on top at its centre in the frame drawn last.
#[allow(dead_code)]
pub(crate) fn typing_field_said(window: &Window) -> String {
    FIELDS.with_borrow(|fields| {
        let Some(key) = fields.focused() else { return format!("focused=none fields={}", fields.len()) };
        let Some(field) = fields.get(key) else { return format!("focused={key} gone") };
        let (cx, cy) = field.frame.center();
        let r = field.frame;
        format!(
            "focused={key} frame={} typing={} delay_focus={} center={cx:.1},{cy:.1} visible={} same_window={} covers_second_tap={} fields={}",
            crate::platform::keyboard_log::rect(r.x.into(), r.y.into(), r.w.into(), r.h.into()),
            field.data.typing,
            field.delay_focus,
            field.data.visible((cx, cy), window),
            field.data.window == window.window_handle(),
            crate::platform::keyboard_log::covers_second_tap(r.x.into(), r.y.into(), r.w.into(), r.h.into()),
            fields.len()
        )
    })
}

/// The focused field's number, as last drawn.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub(crate) fn focused_field() -> Option<u64> {
    FIELDS.with_borrow(|fields| fields.focused())
}

/// The fields UIKit may write into when the Pencil is in `area`.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
fn elements_in(area: Rect, window: &Window) -> Vec<u64> {
    FIELDS.with_borrow(|fields| fields.in_rect(area, |e: &Element<Field>, probe| e.data.visible(probe, window)))
}

/// Focuses the field `key` for writing that starts at `at`, as UIKit asks. False when the field has gone.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
fn focus_field(key: u64, at: (f32, f32), window: &mut Window, cx: &mut App) -> bool {
    let Some(focus) = FIELDS.with_borrow(|fields| fields.get(key).map(|e| e.data.focus.clone())) else {
        return false;
    };
    let focused = focus(at, window, cx);
    if !focused {
        FIELDS.with_borrow_mut(|fields| fields.remove(key));
    }
    focused
}

/// A field not yet focused is opened if it is a label, and gets its caret at the character under `at` (the end,
/// when the Pencil is past the text), so nothing moves under the Pencil; one already focused keeps its
/// selection. Then the keyboard is asked for, which makes GPUI's text responder the first responder (with the
/// Pencil, iPadOS shows its Scribble palette rather than the keyboard).
fn focus_at<M: InputModeKind>(input: &Entity<InputBaseState<M>>, open: Option<&dyn Fn(&mut Window, &mut App)>, at: (f32, f32), window: &mut Window, cx: &mut App) -> bool {
    use gpui_kit::base::input::RopeExt as _;
    use gpui_kit::EntityInputHandler as _;
    if !gpui_kit::Focusable::focus_handle(input.read(cx), cx).is_focused(window) {
        if let Some(open) = open {
            open(window, cx);
        }
        input.update(cx, |state, cx| {
            let utf16 = state.character_index_for_point(point(at), window, cx);
            let text = state.text();
            let offset = utf16.map_or(text.len(), |utf16| text.offset_utf16_to_offset(utf16));
            let position = text.offset_to_position(offset);
            state.set_cursor_position(position, window, cx);
        });
    }
    window.request_virtual_keyboard();
    true
}

/// Puts Scribble on `window`'s view, once. Call it as the iPad's main window draws; elsewhere it does nothing.
pub fn install(window: &mut Window, cx: &mut App) {
    #[cfg(target_os = "ios")]
    ios::install(window, cx);
    #[cfg(not(target_os = "ios"))]
    let _ = (window, cx);
}

#[cfg(target_os = "ios")]
mod ios {
    use std::cell::RefCell;
    use std::ptr::NonNull;
    use std::time::Duration;

    use block2::DynBlock;
    use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp, Window};
    use objc2::rc::{Retained, Weak};
    use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};
    use objc2_foundation::{NSArray, NSNumber};
    use objc2_ui_kit::{UIIndirectScribbleInteraction, UIIndirectScribbleInteractionDelegate, UIResponder, UIScribbleElementIdentifier, UIView};

    use super::{Rect, FIELDS};

    /// How long UIKit waits, at most, for the field it asked to focus to take the text: GPUI focuses it at once,
    /// and its text responder takes over after the next frame.
    const FOCUS_WAIT: Duration = Duration::from_millis(1000);
    const FOCUS_POLL: Duration = Duration::from_millis(16);

    pub struct Ivars {
        window: AnyWindowHandle,
        cx: AsyncApp,
        /// The interaction's view, GPUI's Metal view. Weak: the view keeps the interaction, which keeps this.
        view: Weak<UIView>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "AlcyoScribbleDelegate"]
        #[ivars = Ivars]
        pub struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UIIndirectScribbleInteractionDelegate for Delegate {
            #[unsafe(method(indirectScribbleInteraction:requestElementsInRect:completion:))]
            fn request_elements(
                &self,
                _interaction: &UIIndirectScribbleInteraction,
                rect: CGRect,
                completion: &DynBlock<dyn Fn(NonNull<NSArray<UIScribbleElementIdentifier>>)>,
            ) {
                self.request_elements_in(rect, completion);
            }

            #[unsafe(method(indirectScribbleInteraction:isElementFocused:))]
            fn is_element_focused(
                &self,
                _interaction: &UIIndirectScribbleInteraction,
                element: &UIScribbleElementIdentifier,
            ) -> bool {
                self.focused(element)
            }

            #[unsafe(method(indirectScribbleInteraction:frameForElement:))]
            fn frame_for_element(
                &self,
                _interaction: &UIIndirectScribbleInteraction,
                element: &UIScribbleElementIdentifier,
            ) -> CGRect {
                cg_rect(key(element).map_or_else(Rect::default, |key| FIELDS.with_borrow(|fields| fields.frame(key))))
            }

            #[unsafe(method(indirectScribbleInteraction:focusElementIfNeeded:referencePoint:completion:))]
            fn focus_element_if_needed(
                &self,
                _interaction: &UIIndirectScribbleInteraction,
                element: &UIScribbleElementIdentifier,
                reference: CGPoint,
                completion: &DynBlock<dyn Fn(*mut UIResponder)>,
            ) {
                self.focus_element(element, reference, completion);
            }

            #[unsafe(method(indirectScribbleInteraction:shouldDelayFocusForElement:))]
            fn should_delay_focus(
                &self,
                _interaction: &UIIndirectScribbleInteraction,
                element: &UIScribbleElementIdentifier,
            ) -> bool {
                key(element).is_some_and(|key| FIELDS.with_borrow(|fields| fields.delays_focus(key)))
            }

            #[unsafe(method(indirectScribbleInteraction:willBeginWritingInElement:))]
            fn will_begin_writing(&self, _interaction: &UIIndirectScribbleInteraction, element: &UIScribbleElementIdentifier) {
                if let Some(key) = key(element) {
                    FIELDS.with_borrow_mut(|fields| fields.begin_writing(key));
                }
            }

            #[unsafe(method(indirectScribbleInteraction:didFinishWritingInElement:))]
            fn did_finish_writing(&self, _interaction: &UIIndirectScribbleInteraction, element: &UIScribbleElementIdentifier) {
                if let Some(key) = key(element) {
                    FIELDS.with_borrow_mut(|fields| fields.finish_writing(key));
                }
            }
        }
    );

    impl Delegate {
        fn new(window: AnyWindowHandle, cx: AsyncApp, view: &UIView, mtm: MainThreadMarker) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(Ivars { window, cx, view: Weak::new(view) });
            unsafe { msg_send![super(this), init] }
        }

        /// Answered once GPUI is free to say what covers what: the delegate is called from UIKit's own event
        /// handling, outside of GPUI, and UIKit takes the answer later.
        fn request_elements_in(&self, area: CGRect, completion: &DynBlock<dyn Fn(NonNull<NSArray<UIScribbleElementIdentifier>>)>) {
            let completion = completion.copy();
            let window = self.ivars().window;
            let area = Rect::new(area.origin.x as f32, area.origin.y as f32, area.size.width as f32, area.size.height as f32);
            self.ivars()
                .cx
                .spawn(async move |cx| {
                    let keys = cx.update_window(window, |_, window, _| super::elements_in(area, window)).unwrap_or_default();
                    let numbers: Vec<Retained<NSNumber>> = keys.into_iter().map(NSNumber::new_u64).collect();
                    let array = NSArray::from_retained_slice(&numbers);
                    // NSNumbers are the identifiers: any object that can be copied and compared will do.
                    let array: &NSArray<UIScribbleElementIdentifier> = unsafe { array.cast_unchecked() };
                    completion.call((NonNull::from(array),));
                })
                .detach();
        }

        /// UIKit counts a field focused only once its text goes to GPUI's responder: focused in GPUI with the
        /// keyboard dismissed, it is focused again (which brings the responder back).
        fn focused(&self, element: &AnyObject) -> bool {
            let ours = key(element).is_some_and(|key| FIELDS.with_borrow(|fields| fields.is_focused(key)));
            ours && self.ivars().view.load().and_then(|view| text_responder(&view)).is_some()
        }

        fn focus_element(&self, element: &AnyObject, at: CGPoint, completion: &DynBlock<dyn Fn(*mut UIResponder)>) {
            let completion = completion.copy();
            let (window, view) = (self.ivars().window, self.ivars().view.clone());
            let Some(key) = key(element) else {
                completion.call((std::ptr::null_mut(),));
                return;
            };
            let at = (at.x as f32, at.y as f32);
            self.ivars()
                .cx
                .spawn(async move |cx| {
                    let focusing = cx.update_window(window, |_, window, cx| super::focus_field(key, at, window, cx)).unwrap_or(false);
                    let mut responder = None;
                    if focusing {
                        let started = std::time::Instant::now();
                        while started.elapsed() < FOCUS_WAIT {
                            responder = view.load().and_then(|view| text_responder(&view));
                            if responder.is_some() {
                                break;
                            }
                            cx.background_executor().timer(FOCUS_POLL).await;
                        }
                    }
                    // Nil when the field went or never took the text: UIKit then gives up on this writing.
                    let responder = responder.as_ref().map_or(std::ptr::null_mut(), |r| Retained::as_ptr(r).cast_mut());
                    completion.call((responder,));
                })
                .detach();
        }
    }

    fn key(element: &AnyObject) -> Option<u64> {
        element.downcast_ref::<NSNumber>().map(NSNumber::as_u64)
    }

    fn cg_rect(r: Rect) -> CGRect {
        CGRect::new(CGPoint::new(r.x as f64, r.y as f64), CGSize::new(r.w as f64, r.h as f64))
    }

    /// GPUI's hidden text responder (gpui-pre-ios's `GPUITextInputView`, a subview of the Metal view), when it is
    /// the first responder: then text UIKit inserts goes to the focused field.
    fn text_responder(view: &UIView) -> Option<Retained<UIResponder>> {
        view.subviews()
            .iter()
            .find(|sub| sub.class().name().to_bytes() == b"GPUITextInputView" && sub.isFirstResponder())
            .map(Retained::into_super)
    }

    thread_local! {
        /// The delegates, kept: an interaction holds its delegate weakly. One per window.
        static INSTALLED: RefCell<Vec<(AnyWindowHandle, Retained<Delegate>)>> = const { RefCell::new(Vec::new()) };
    }

    pub fn install(window: &mut Window, cx: &mut App) {
        let handle = window.window_handle();
        if INSTALLED.with_borrow(|installed| installed.iter().any(|(w, _)| *w == handle)) {
            return;
        }
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Some(view) = metal_view(window) else {
            return;
        };
        let delegate = Delegate::new(handle, cx.to_async(), &view, mtm);
        let interaction = UIIndirectScribbleInteraction::initWithDelegate(UIIndirectScribbleInteraction::alloc(mtm), ProtocolObject::from_ref(&*delegate));
        view.addInteraction(ProtocolObject::from_ref(&*interaction));
        INSTALLED.with_borrow_mut(|installed| installed.push((handle, delegate)));
    }

    /// The UIView GPUI draws the window in, from its raw window handle.
    fn metal_view(window: &Window) -> Option<Retained<UIView>> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        // Spelled out: Window's own `window_handle` is GPUI's handle, not the raw one.
        let RawWindowHandle::UiKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw() else {
            return None;
        };
        // SAFETY: GPUI's window handle on the iPad is its UIView, alive while the window is.
        unsafe { Retained::retain(handle.ui_view.as_ptr().cast::<UIView>()) }
    }
}
