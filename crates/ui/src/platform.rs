//! What differs on the iPad, kept in one place.
//!
//! The desktop takes its platform from gpui-kit; the iPad brings Zed's UIKit and Metal one itself. iOS
//! lets an app start no other program, so the board model's server (llama-server) runs inside the app there
//! (crates/llama), and other servers, as meeting search's, do not run.

/// The application, on the platform this build is for.
pub fn application() -> gpui_kit::Application {
    #[cfg(target_os = "ios")]
    {
        gpui_kit::Application::with_platform(gpui_ios::current_platform(false))
    }
    #[cfg(not(target_os = "ios"))]
    {
        gpui_kit::application()
    }
}

/// Whether the app may start programs of its own, as the meeting search model's server is: not on the iPad.
pub const OWN_PROGRAMS: bool = !cfg!(target_os = "ios");

/// Whether a board model can run on this device. Always on a desktop, where it is a program of its own. On the iPad
/// it runs inside the app (alcyo-llama), on one with memory enough for the 4B model: 8 GB, as an iPad Air with M2
/// has. iPadOS lets an app use only part of it, so starting the model checks again what is left.
pub fn local_models() -> bool {
    #[cfg(target_os = "ios")]
    {
        const ENOUGH: u64 = 7 << 30;
        alcyo_llama::BUILT_IN && alcyo_llama::physical_memory().is_some_and(|bytes| bytes >= ENOUGH)
    }
    #[cfg(not(target_os = "ios"))]
    {
        true
    }
}

/// Whether the window is laid out for the iPad: the board over the whole screen, with everything else
/// floating over it (crates/ui/src/ipad.rs), rather than the desktop's title bar, dock and side panel.
///
/// Always on the iPad. As a development aid, a desktop build takes it too when started with
/// `ALCYO_IPAD_LAYOUT=1`, so the iPad's screen can be worked on and screenshotted at its size without one.
pub fn ipad_layout() -> bool {
    if cfg!(target_os = "ios") {
        return true;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("ALCYO_IPAD_LAYOUT").is_ok_and(|v| v == "1"))
}

/// What the system draws over the window, for the iPad layout to keep clear of: the status bar, the home
/// indicator and a rounded screen's corners. A desktop build laid out for the iPad gets an iPad's landscape
/// insets (a 24 pt status bar, a 20 pt home indicator), so it lines up with the iPad's screen.
pub fn safe_area(window: &gpui_kit::Window) -> gpui_kit::Edges<gpui_kit::Pixels> {
    if cfg!(target_os = "ios") {
        window.insets().safe_area
    } else {
        gpui_kit::Edges { top: gpui_kit::px(24.), bottom: gpui_kit::px(20.), left: gpui_kit::px(0.), right: gpui_kit::px(0.) }
    }
}

/// How far up from the window's bottom UIKit's keyboard layout guide reaches now: the docked keyboard where it is up,
/// the home indicator (the safe area's bottom) where it is put away or floats. What the window is told of the keyboard
/// is the last frame it was sent, whole, even one sent as it went away (the iPad mini across: 185 left over after the
/// keyboard was put away); this is what is there. `None` off the iPad, or where the view cannot be had.
pub fn keyboard_guide(window: &gpui_kit::Window) -> Option<f32> {
    #[cfg(target_os = "ios")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        // Spelled out: Window's own `window_handle` is GPUI's handle, not the raw one.
        let RawWindowHandle::UiKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw() else {
            return None;
        };
        // SAFETY: GPUI's window handle on the iPad is its UIView, alive while the window is.
        let view = unsafe { objc2::rc::Retained::retain(handle.ui_view.as_ptr().cast::<objc2_ui_kit::UIView>()) }?;
        let guide = view.keyboardLayoutGuide().layoutFrame();
        Some((view.bounds().size.height - guide.origin.y) as f32)
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = window;
        None
    }
}

/// Whether the docked keyboard, just hidden (UIKeyboardDidHide), was put away by the person with the field still
/// taking the keys, so GPUI should be told as if it had dismissed it itself: the app active (not leaving for another
/// app or the background, which hide the keyboard to bring it back), the window's text input still first responder
/// (not one the app resigned, or a field that let go), and the keyboard's end frame at or below the view's bottom (gone
/// down, not undocked to float over it).
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub fn keyboard_put_away(active: bool, input_first_responder: bool, end_top: f32, view_bottom: f32) -> bool {
    active && input_first_responder && end_top >= view_bottom
}

/// The keyboard put away by the person, followed for one window from UIKit's notifications while this is kept;
/// dropped, the window is no longer followed. On iPadOS 26.5 the keyboard's hide key hides the docked keyboard but
/// leaves GPUI's text input view first responder: 32 ms later UIKit shows a keyboard of 185 points, with no animation,
/// that is not there, the panel stays raised over it, and a tap on the field asks a first responder to become one
/// again, which does nothing. Told that the keyboard was dismissed, GPUI lets the field's input go without moving its
/// focus or text, and the next tap on the field brings the keyboard back ([`keyboard_put_away`]).
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub struct KeyboardWatch {
    #[cfg(target_os = "ios")]
    observer: Option<objc2::rc::Retained<objc2::runtime::AnyObject>>,
}

/// The window's keyboard followed from now on, on the iPad; `None` elsewhere.
pub fn watch_keyboard(window: &gpui_kit::Window, cx: &gpui_kit::App) -> Option<KeyboardWatch> {
    #[cfg(target_os = "ios")]
    {
        use gpui_kit::AppContext as _;
        use objc2::rc::{Retained, Weak};
        use objc2::runtime::AnyObject;
        use objc2::{class, msg_send};
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let handle = window.window_handle();
        // Spelled out: Window's own `window_handle` is GPUI's handle, not the raw one.
        let Some(RawWindowHandle::UiKit(raw)) = HasWindowHandle::window_handle(window).ok().map(|h| h.as_raw()) else {
            return None;
        };
        // SAFETY: GPUI's window handle on the iPad is its UIView, alive while the window is.
        let view = unsafe { Retained::retain(raw.ui_view.as_ptr().cast::<objc2_ui_kit::UIView>()) }?;
        // Held weakly: this outlives no window.
        let view = Weak::from_retained(&view);
        // QA only (qa/pad-handwriting-sim, reverted after): every keyboard notification, logged.
        keyboard_probe::install(window);
        let cx = cx.to_async();
        // QA only: whether GPUI has an element focused, looked at every 250 ms and logged when it changes.
        if keyboard_probe::on() {
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                    let looked = cx.update_window(handle, |_, window, cx| {
                        keyboard_probe::focus(window.focused(cx).is_some());
                        keyboard_probe::interaction_said();
                        keyboard_probe::rescue(window);
                    });
                    if looked.is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        let block = block2::RcBlock::new(move |posted: std::ptr::NonNull<AnyObject>| {
            let Some(view) = view.load() else { return };
            // SAFETY: posted on the main thread, as UIKit posts the keyboard's notifications.
            if unsafe { keyboard::put_away(&view, posted) } {
                // QA only: with ALCYO_KEYBOARD_DIRECT=1 GPUI keeps the field; the layout's leftovers are held at zero.
                if keyboard_probe::direct_on() {
                    keyboard_probe::hold();
                    return;
                }
                keyboard_probe::said("dismiss scheduled");
                // Told after, not now: the notification can come while the app is being updated.
                cx.spawn(async move |cx| {
                    let told = cx.update_window(handle, |_, window, cx| {
                        keyboard_probe::said(&format!("dismiss run focus_before={} {}", window.focused(cx).is_some(), keyboard_probe::responders()));
                        window.dismiss_virtual_keyboard();
                        keyboard_probe::said(&format!("dismiss done focus_after={} {}", window.focused(cx).is_some(), keyboard_probe::responders()));
                        keyboard_probe::arm();
                    });
                    if told.is_err() {
                        keyboard_probe::said("dismiss window gone");
                    }
                })
                .detach();
            }
        });
        // QA only: ALCYO_KEYBOARD_LOG=willhide judges on WillHide instead, to compare.
        let observed = if keyboard_probe::will_hide() { "UIKeyboardWillHideNotification" } else { "UIKeyboardDidHideNotification" };
        keyboard_probe::said(&format!("watch registered window={:?} on={observed}", handle.window_id()));
        let name = std::ffi::CString::new(observed).unwrap_or_default();
        // SAFETY: on the main thread, as the window is drawn; the centre keeps its own copy of the block.
        let observer: Option<Retained<AnyObject>> = unsafe {
            let center: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
            let name: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: name.as_ptr()];
            msg_send![center, addObserverForName: name, object: std::ptr::null_mut::<AnyObject>(), queue: std::ptr::null_mut::<AnyObject>(), usingBlock: &*block]
        };
        Some(KeyboardWatch { observer })
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = (window, cx);
        None
    }
}

#[cfg(target_os = "ios")]
impl Drop for KeyboardWatch {
    fn drop(&mut self) {
        use objc2::runtime::AnyObject;
        use objc2::{class, msg_send};
        keyboard_probe::said("watch dropped");
        let Some(observer) = self.observer.take() else { return };
        // SAFETY: on the main thread, where the window that kept it goes; the observer as the centre gave it.
        unsafe {
            let center: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
            let _: () = msg_send![center, removeObserver: &*observer];
        }
    }
}

#[cfg(target_os = "ios")]
mod keyboard {
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};
    use objc2_core_foundation::CGRect;
    use objc2_ui_kit::UIView;
    use std::ptr::NonNull;

    /// [`super::keyboard_put_away`] for a UIKeyboardDidHide notification `posted` and the window's `view`.
    ///
    /// # Safety
    /// On the main thread, with `posted` a notification UIKit posted.
    pub(super) unsafe fn put_away(view: &UIView, posted: NonNull<AnyObject>) -> bool {
        unsafe {
            let app: *mut AnyObject = msg_send![class!(UIApplication), sharedApplication];
            // UIApplicationStateActive.
            let active = !app.is_null() && {
                let state: isize = msg_send![app, applicationState];
                state == 0
            };
            // GPUI's text input view is one of the window's view's own subviews.
            let subviews: *mut AnyObject = msg_send![view, subviews];
            let count: usize = if subviews.is_null() { 0 } else { msg_send![subviews, count] };
            let first = (0..count).any(|i| {
                let sub: *mut AnyObject = msg_send![subviews, objectAtIndex: i];
                let first: Bool = msg_send![sub, isFirstResponder];
                first.as_bool()
            });
            let Some(end) = end_frame(view, posted) else {
                super::keyboard_probe::said(&format!("put_away active={active} first={first} no end frame -> false"));
                return false;
            };
            let bounds = view.bounds();
            let put_away = super::keyboard_put_away(active, first, end.origin.y as f32, (bounds.origin.y + bounds.size.height) as f32);
            super::keyboard_probe::said(&format!("put_away active={active} first={first} end_top={:.1} view_bottom={:.1} -> {put_away}", end.origin.y, bounds.origin.y + bounds.size.height));
            put_away
        }
    }

    /// The keyboard's end frame in `view`.
    unsafe fn end_frame(view: &UIView, posted: NonNull<AnyObject>) -> Option<CGRect> {
        unsafe {
            let info: *mut AnyObject = msg_send![posted.as_ptr(), userInfo];
            if info.is_null() {
                return None;
            }
            let key = std::ffi::CString::new("UIKeyboardFrameEndUserInfoKey").unwrap_or_default();
            let key: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: key.as_ptr()];
            let value: *mut AnyObject = msg_send![info, objectForKey: key];
            if value.is_null() {
                return None;
            }
            let end: CGRect = msg_send![value, CGRectValue];
            let window: *mut AnyObject = msg_send![view, window];
            if window.is_null() {
                return None;
            }
            let screen: *mut AnyObject = msg_send![window, screen];
            let space: *mut AnyObject = msg_send![screen, coordinateSpace];
            Some(msg_send![view, convertRect: end, fromCoordinateSpace: space])
        }
    }
}

/// QA only (qa/pad-handwriting-sim, reverted after): what the iPad layout used for the keyboard, logged when it
/// changes with ALCYO_KEYBOARD_LOG set. Nothing without it, and nothing off the iPad.
/// QA only (qa/pad-handwriting-sim, reverted after): with ALCYO_KEYBOARD_DIRECT=1, after a put-away the field is kept
/// (no dismissal) and, while so held, a leftover where what the window was told, the guide and the safe bottom all
/// differ, told above guide above safe (185, 71, 20 on the mini), covers nothing; the told height equal to the guide
/// and above the safe bottom, a keyboard really there, ends the hold. `shown` as it was otherwise.
pub fn keyboard_direct_hold(reported: f32, guide: Option<f32>, safe_bottom: f32, shown: f32) -> f32 {
    #[cfg(target_os = "ios")]
    return keyboard_probe::held(reported, guide, safe_bottom, shown);
    #[cfg(not(target_os = "ios"))]
    {
        let _ = (reported, guide, safe_bottom);
        shown
    }
}

pub fn keyboard_layout_said(reported: f32, guide: Option<f32>, safe_bottom: f32, shown: f32) {
    #[cfg(target_os = "ios")]
    keyboard_probe::layout(reported, guide, safe_bottom, shown);
    #[cfg(not(target_os = "ios"))]
    let _ = (reported, guide, safe_bottom, shown);
}

/// QA only (qa/pad-handwriting-sim, reverted after): with ALCYO_KEYBOARD_LOG=1, every keyboard notification, the
/// first responders, GPUI's focus, what the watch judged and when it told GPUI, and what the layout used, to
/// Documents/keyboard.log. With ALCYO_KEYBOARD_LOG=willhide, the same to Documents/keyboard-willhide.log, and the watch
/// judges on UIKeyboardWillHide rather than UIKeyboardDidHide, to compare. Geometry, times and booleans only.
#[cfg(target_os = "ios")]
mod keyboard_probe {
    use objc2::rc::{Retained, Weak};
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};
    use objc2_core_foundation::CGRect;
    use objc2_ui_kit::UIView;
    use std::cell::{Cell, RefCell};
    use std::io::Write;
    use std::ptr::NonNull;
    use std::sync::OnceLock;
    use std::time::Instant;

    const MOST_LINES: usize = 3000;
    const MOST_BYTES: u64 = 512 * 1024;
    const NAMES: [&str; 6] = [
        "UIKeyboardWillShowNotification",
        "UIKeyboardDidShowNotification",
        "UIKeyboardWillHideNotification",
        "UIKeyboardDidHideNotification",
        "UIKeyboardWillChangeFrameNotification",
        "UIKeyboardDidChangeFrameNotification",
    ];

    thread_local! {
        static INSTALLED: Cell<bool> = const { Cell::new(false) };
        /// The window's view, held weakly, for whether it or one of its subviews takes the keys.
        static VIEW: RefCell<Option<Weak<UIView>>> = const { RefCell::new(None) };
        static LAST: RefCell<String> = const { RefCell::new(String::new()) };
        static FOCUSED: Cell<Option<bool>> = const { Cell::new(None) };
        // The rescue (ALCYO_KEYBOARD_RESCUE=1): armed by a put-away dismissal, started when the field is first
        // responder again, a step every ~2 s until a keyboard is on the screen.
        static ARMED: Cell<bool> = const { Cell::new(false) };
        static WAS_FIRST: Cell<bool> = const { Cell::new(false) };
        static STARTED: Cell<Option<Instant>> = const { Cell::new(None) };
        static STEP: Cell<u8> = const { Cell::new(0) };
        /// A keyboard notification with some of the keyboard over the view, since the rescue started.
        static SHOWN: Cell<bool> = const { Cell::new(false) };
        static FIELD: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
        /// direct: a put-away kept rather than dismissed, and whether a leftover has been zeroed since.
        static DIRECT_HOLD: Cell<bool> = const { Cell::new(false) };
        static DIRECT_ZEROED: Cell<bool> = const { Cell::new(false) };
        /// direct: GPUI's text input view, with the interaction on it; its frame and alpha while expanded after the
        /// first hold, and whether it has been expanded once.
        static INPUT_VIEW: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
        static EXPANDED: Cell<Option<(CGRect, f64)>> = const { Cell::new(None) };
        static EXPANDED_ONCE: Cell<bool> = const { Cell::new(false) };
        /// The text interaction added (interaction or direct), and its last noted state.
        static INTERACTION: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
        static INTERACTION_LAST: RefCell<String> = const { RefCell::new(String::new()) };
        static WRITTEN: Cell<usize> = const { Cell::new(0) };
    }

    /// The log's file, and so whether this is on: ALCYO_KEYBOARD_LOG=1 or willhide.
    fn file() -> Option<&'static str> {
        static FILE: OnceLock<Option<&'static str>> = OnceLock::new();
        *FILE.get_or_init(|| match std::env::var("ALCYO_KEYBOARD_LOG").as_deref() {
            Ok("1") => Some("keyboard.log"),
            Ok("willhide") => Some("keyboard-willhide.log"),
            _ => None,
        })
    }

    pub(super) fn on() -> bool {
        file().is_some()
    }

    /// The comparison: the watch judges on UIKeyboardWillHide.
    pub(super) fn will_hide() -> bool {
        file() == Some("keyboard-willhide.log")
    }

    pub(super) fn said(line: &str) {
        let Some(name) = file() else { return };
        static START: OnceLock<Instant> = OnceLock::new();
        let start = *START.get_or_init(Instant::now);
        if WRITTEN.with(|n| n.replace(n.get() + 1)) >= MOST_LINES {
            return;
        }
        let Some(home) = std::env::var_os("HOME") else { return };
        let dir = std::path::Path::new(&home).join("Documents");
        let path = dir.join(name);
        if std::fs::metadata(&path).is_ok_and(|m| m.len() >= MOST_BYTES) {
            return;
        }
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            // The wall clock too, to line it up with XCUITest's steps (their @ times).
            let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
            let _ = writeln!(file, "{:.3} @{wall:.3} {line}", start.elapsed().as_secs_f64());
        }
    }

    fn rect(r: CGRect) -> String {
        format!("{:.1},{:.1} {:.1}x{:.1}", r.origin.x, r.origin.y, r.size.width, r.size.height)
    }

    /// An NSString for `s`, autoreleased, for the call it is made for.
    unsafe fn string(s: &str) -> *mut AnyObject {
        let c = std::ffi::CString::new(s).unwrap_or_default();
        unsafe { msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()] }
    }

    /// Whether the window's view is the first responder, and each of its direct subviews in order (GPUI's text input
    /// view among them): booleans only.
    pub(super) fn responders() -> String {
        let Some(view) = VIEW.with_borrow(|view| view.as_ref().and_then(Weak::load)) else { return "first=none".to_string() };
        unsafe {
            let first: Bool = msg_send![&*view, isFirstResponder];
            let subviews: *mut AnyObject = msg_send![&*view, subviews];
            let count: usize = if subviews.is_null() { 0 } else { msg_send![subviews, count] };
            let each: Vec<String> = (0..count)
                .map(|i| {
                    let sub: *mut AnyObject = msg_send![subviews, objectAtIndex: i];
                    let first: Bool = msg_send![sub, isFirstResponder];
                    first.as_bool().to_string()
                })
                .collect();
            format!("first view={} subviews=[{}]", first.as_bool(), each.join(","))
        }
    }

    pub(super) fn layout(reported: f32, guide: Option<f32>, safe_bottom: f32, shown: f32) {
        if file().is_none() {
            return;
        }
        let line = format!("layout reported={reported:.1} guide={} safe_bottom={safe_bottom:.1} shown={shown:.1} {}", guide.map_or("none".to_string(), |g| format!("{g:.1}")), responders());
        if LAST.with(|last| last.replace(line.clone()) != line) {
            said(&line);
        }
    }

    pub(super) fn focus(focused: bool) {
        if file().is_some() && FOCUSED.with(|last| last.replace(Some(focused))) != Some(focused) {
            said(&format!("focus gpui={focused} {}", responders()));
        }
    }

    /// The window's view's direct subview that is first responder (GPUI's text input view), if one is.
    fn first_subview() -> Option<Retained<AnyObject>> {
        let view = VIEW.with_borrow(|view| view.as_ref().and_then(Weak::load))?;
        unsafe {
            let subviews: *mut AnyObject = msg_send![&*view, subviews];
            let count: usize = if subviews.is_null() { 0 } else { msg_send![subviews, count] };
            (0..count).find_map(|i| {
                let sub: *mut AnyObject = msg_send![subviews, objectAtIndex: i];
                let first: Bool = msg_send![sub, isFirstResponder];
                if first.as_bool() { Retained::retain(sub) } else { None }
            })
        }
    }

    pub(super) fn arm() {
        if rescue_on() {
            ARMED.set(true);
            said("rescue armed");
        }
    }

    pub(super) fn direct_on() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        file().is_some() && *ON.get_or_init(|| std::env::var("ALCYO_KEYBOARD_DIRECT").is_ok_and(|v| v == "1"))
    }

    /// The put-away kept as direct hold: GPUI not told, its field still first responder.
    pub(super) fn hold() {
        DIRECT_HOLD.set(true);
        said(&format!("direct hold: dismissal skipped {}", responders()));
        expand();
    }

    /// QA only, direct: after the first hold, GPUI's text input view, still first responder, laid over the whole
    /// window's view (its bounds), clear and at alpha 1, so a real tap lands on it and its text interaction; logged:
    /// its frame, whether the centre is inside it and whether the window's view hit-tests to it there. No tap made.
    fn expand() {
        if EXPANDED_ONCE.replace(true) {
            return;
        }
        let Some(input) = INPUT_VIEW.with_borrow(|kept| kept.clone()) else {
            said("direct: no input view to expand");
            return;
        };
        let Some(view) = VIEW.with_borrow(|view| view.as_ref().and_then(Weak::load)) else { return };
        unsafe {
            let frame: CGRect = msg_send![&*input, frame];
            let alpha: f64 = msg_send![&*input, alpha];
            EXPANDED.set(Some((frame, alpha)));
            let clear: *mut AnyObject = msg_send![class!(UIColor), clearColor];
            let _: () = msg_send![&*input, setBackgroundColor: clear];
            let _: () = msg_send![&*input, setAlpha: 1.0f64];
            let bounds = view.bounds();
            let _: () = msg_send![&*input, setFrame: bounds];
            let now: CGRect = msg_send![&*input, frame];
            let centre = objc2_core_foundation::CGPoint::new(bounds.origin.x + bounds.size.width / 2.0, bounds.origin.y + bounds.size.height / 2.0);
            let local: objc2_core_foundation::CGPoint = msg_send![&*input, convertPoint: centre, fromView: &*view];
            let inside: Bool = msg_send![&*input, pointInside: local, withEvent: std::ptr::null_mut::<AnyObject>()];
            let hit: *mut AnyObject = msg_send![&*view, hitTest: centre, withEvent: std::ptr::null_mut::<AnyObject>()];
            let shown_in: *mut AnyObject = msg_send![&*input, textInputView];
            let me = Retained::as_ptr(&input).cast_mut();
            said(&format!(
                "direct: input expanded frame={} (was {}) alpha 1 point_inside={} hit_is_input={} text_input_view_is_input={} {}",
                rect(now),
                rect(frame),
                inside.as_bool(),
                hit == me,
                shown_in == me,
                responders()
            ));
        }
    }

    /// QA only, direct: GPUI's text input view back to its frame and alpha once a keyboard is up again.
    fn shrink() {
        let Some((frame, alpha)) = EXPANDED.take() else { return };
        let Some(input) = INPUT_VIEW.with_borrow(|kept| kept.clone()) else { return };
        unsafe {
            let _: () = msg_send![&*input, setFrame: frame];
            let _: () = msg_send![&*input, setAlpha: alpha];
            let _: () = msg_send![&*input, setBackgroundColor: std::ptr::null_mut::<AnyObject>()];
            let now: CGRect = msg_send![&*input, frame];
            said(&format!("direct: input back to frame={} alpha={alpha:.2} {}", rect(now), responders()));
        }
    }

    pub(super) fn held(reported: f32, guide: Option<f32>, safe_bottom: f32, shown: f32) -> f32 {
        if !DIRECT_HOLD.get() {
            return shown;
        }
        let Some(guide) = guide else { return shown };
        if reported > guide && guide > safe_bottom {
            if !DIRECT_ZEROED.replace(true) {
                said(&format!("direct hold: leftover reported={reported:.1} guide={guide:.1} safe_bottom={safe_bottom:.1} taken as 0 (was {shown:.1})"));
            }
            return 0.0;
        }
        if reported == guide && reported > safe_bottom {
            DIRECT_HOLD.set(false);
            DIRECT_ZEROED.set(false);
            said(&format!("direct hold ended: a keyboard of {reported:.1} {}", responders()));
            shrink();
        }
        shown
    }

    fn rescue_on() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        file().is_some() && *ON.get_or_init(|| std::env::var("ALCYO_KEYBOARD_RESCUE").is_ok_and(|v| v == "1"))
    }

    fn rescue_over(how: &str) {
        said(&format!("rescue over: {how} {}", responders()));
        if let Some(field) = FIELD.take() {
            unsafe {
                let _: () = msg_send![&*field, removeFromSuperview];
            }
        }
        STARTED.set(None);
        STEP.set(0);
        ARMED.set(false);
    }

    /// QA only, looked at every 250 ms on the main thread: once the field is first responder again after a put-away,
    /// and no keyboard has come 2 s later, reloadInputViews; 2 s later, resign, then at the next look GPUI's request
    /// for the keyboard; 2 s later, a native UITextField made first responder, then 2 s later taken away and the
    /// keyboard asked for again. Before each step, a keyboard over the view since the start ends it, as noted.
    pub(super) fn rescue(window: &gpui_kit::Window) {
        if !rescue_on() {
            return;
        }
        let first = first_subview();
        let was = WAS_FIRST.replace(first.is_some());
        if ARMED.get() && first.is_some() && !was && STARTED.get().is_none() {
            STARTED.set(Some(Instant::now()));
            STEP.set(0);
            SHOWN.set(false);
            said(&format!("rescue start: the field first responder again {}", responders()));
        }
        let Some(started) = STARTED.get() else { return };
        let at = started.elapsed().as_secs_f32();
        let step = STEP.get();
        let due = [2.0, 4.0, 4.25, 6.25, 8.25, 8.5, 10.5];
        if at < due[usize::from(step).min(due.len() - 1)] {
            return;
        }
        let shown = SHOWN.get();
        unsafe {
            match step {
                0 if shown => rescue_over("a keyboard came, nothing done"),
                0 => {
                    match &first {
                        Some(sub) => {
                            let _: () = msg_send![&**sub, reloadInputViews];
                            said(&format!("rescue 1: reloadInputViews {}", responders()));
                        }
                        None => said(&format!("rescue 1: no first responder to reload {}", responders())),
                    }
                    STEP.set(1);
                }
                1 if shown => rescue_over("recovered after reloadInputViews"),
                1 => {
                    let resigned = first.as_ref().is_some_and(|sub| {
                        let done: Bool = msg_send![&**sub, resignFirstResponder];
                        done.as_bool()
                    });
                    said(&format!("rescue 2: resignFirstResponder resigned={resigned} {}", responders()));
                    STEP.set(2);
                }
                2 => {
                    window.request_virtual_keyboard();
                    said(&format!("rescue 2: request_virtual_keyboard {}", responders()));
                    STEP.set(3);
                }
                3 if shown => rescue_over("recovered after resign then request"),
                3 => {
                    let field: Option<Retained<AnyObject>> = msg_send![class!(UITextField), new];
                    let view = VIEW.with_borrow(|view| view.as_ref().and_then(Weak::load));
                    if let (Some(field), Some(view)) = (field, view) {
                        let frame = CGRect::new(objc2_core_foundation::CGPoint::new(0.0, 0.0), objc2_core_foundation::CGSize::new(1.0, 1.0));
                        let _: () = msg_send![&*field, setFrame: frame];
                        let _: () = msg_send![&*view, addSubview: &*field];
                        let became: Bool = msg_send![&*field, becomeFirstResponder];
                        said(&format!("rescue 3: native UITextField became={} {}", became.as_bool(), responders()));
                        FIELD.set(Some(field));
                    } else {
                        said("rescue 3: no native field");
                    }
                    STEP.set(4);
                }
                4 => {
                    said(&format!("rescue 3: native field had a keyboard={shown}"));
                    if let Some(field) = FIELD.take() {
                        let _: () = msg_send![&*field, removeFromSuperview];
                    }
                    said(&format!("rescue 3: native field taken away {}", responders()));
                    STEP.set(5);
                }
                5 => {
                    SHOWN.set(false);
                    window.request_virtual_keyboard();
                    said(&format!("rescue 3: request_virtual_keyboard {}", responders()));
                    STEP.set(6);
                }
                6 if shown => rescue_over("recovered after the native field"),
                _ => rescue_over("not recovered"),
            }
        }
    }

    /// QA only (ALCYO_KEYBOARD_INTERACTION=1): UIKit's standard editable text interaction bound to GPUI's text input
    /// view, the window's view's one direct subview conforming to UITextInput, and added to that view and kept there.
    /// With ALCYO_KEYBOARD_DIRECT=1 (`on_view`) instead, bound the same but added to the window's view itself, the
    /// Metal view GPUI's touches come to, so its gestures see the taps. Logged: how many such subviews, the input
    /// view's frame, where it was added, whether it was added and bound.
    fn interact(view: &UIView, on_view: bool) {
        let Some(protocol) = objc2::runtime::AnyProtocol::get(c"UITextInput") else {
            said("interaction: no UITextInput protocol");
            return;
        };
        unsafe {
            let subviews: *mut AnyObject = msg_send![view, subviews];
            let count: usize = if subviews.is_null() { 0 } else { msg_send![subviews, count] };
            let inputs: Vec<*mut AnyObject> = (0..count)
                .filter_map(|i| {
                    let sub: *mut AnyObject = msg_send![subviews, objectAtIndex: i];
                    let conforms: Bool = msg_send![sub, conformsToProtocol: protocol];
                    conforms.as_bool().then_some(sub)
                })
                .collect();
            let &[input] = inputs.as_slice() else {
                said(&format!("interaction: {} UITextInput subviews of {count}, none added", inputs.len()));
                return;
            };
            let frame: CGRect = msg_send![input, frame];
            // UITextInteractionModeEditable.
            let interaction: *mut AnyObject = msg_send![class!(UITextInteraction), textInteractionForMode: 0isize];
            if interaction.is_null() {
                said("interaction: none made");
                return;
            }
            let _: () = msg_send![interaction, setTextInput: input];
            // The view it is added to keeps it from here on.
            let host: *mut AnyObject = if on_view { (view as *const UIView).cast_mut().cast() } else { input };
            let _: () = msg_send![host, addInteraction: interaction];
            let interactions: *mut AnyObject = msg_send![host, interactions];
            let added: Bool = if interactions.is_null() { Bool::NO } else { msg_send![interactions, containsObject: interaction] };
            let bound: *mut AnyObject = msg_send![interaction, textInput];
            let shown_in: *mut AnyObject = msg_send![input, textInputView];
            said(&format!(
                "interaction: on={} added={} bound={} text_input_view_is_window_view={} input_frame={} subviews={count}",
                if on_view { "window view" } else { "input view" },
                added.as_bool(),
                bound == input,
                shown_in.cast_const() == (view as *const UIView).cast::<AnyObject>(),
                rect(frame)
            ));
            INTERACTION.set(Retained::retain(interaction));
            INPUT_VIEW.set(Retained::retain(input));
        }
    }

    /// QA only: the added text interaction's gestures, looked at every 250 ms and logged when they change: each one's
    /// state, whether it is enabled and whether it cancels the view's touches. Nothing of the text.
    pub(super) fn interaction_said() {
        let Some(interaction) = INTERACTION.with_borrow(|kept| kept.clone()) else { return };
        let line = unsafe {
            let gestures: *mut AnyObject = msg_send![&*interaction, gesturesForFailureRequirements];
            let count: usize = if gestures.is_null() { 0 } else { msg_send![gestures, count] };
            let each: Vec<String> = (0..count)
                .map(|i| {
                    let g: *mut AnyObject = msg_send![gestures, objectAtIndex: i];
                    let state: isize = msg_send![g, state];
                    let enabled: Bool = msg_send![g, isEnabled];
                    let cancels: Bool = msg_send![g, cancelsTouchesInView];
                    format!("{state}/{}/{}", u8::from(enabled.as_bool()), u8::from(cancels.as_bool()))
                })
                .collect();
            format!("interaction gestures (state/enabled/cancels)=[{}] {}", each.join(","), responders())
        };
        if INTERACTION_LAST.with(|last| last.replace(line.clone()) != line) {
            said(&line);
        }
    }

    /// The six notifications observed once, for the first window's view, held weakly.
    pub(super) fn install(window: &gpui_kit::Window) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if file().is_none() || INSTALLED.with(|done| done.replace(true)) {
            return;
        }
        let Some(RawWindowHandle::UiKit(raw)) = HasWindowHandle::window_handle(window).ok().map(|h| h.as_raw()) else {
            return;
        };
        // SAFETY: GPUI's window handle on the iPad is its UIView, alive while the window is.
        let Some(view) = (unsafe { Retained::retain(raw.ui_view.as_ptr().cast::<UIView>()) }) else {
            return;
        };
        said(&format!("launch judged on {}", if will_hide() { "WillHide" } else { "DidHide" }));
        let interaction = std::env::var("ALCYO_KEYBOARD_INTERACTION").is_ok_and(|v| v == "1");
        let direct = std::env::var("ALCYO_KEYBOARD_DIRECT").is_ok_and(|v| v == "1");
        match (interaction, direct) {
            (true, true) => said("interaction: both ALCYO_KEYBOARD_INTERACTION and ALCYO_KEYBOARD_DIRECT, none added"),
            (true, false) => interact(&view, false),
            // direct: on GPUI's text input view itself, as interaction, expanded over the window after the first hold.
            (false, true) => interact(&view, false),
            (false, false) => {}
        }
        let view = Weak::from_retained(&view);
        VIEW.with_borrow_mut(|kept| *kept = Some(view.clone()));
        unsafe {
            let center: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
            for name in NAMES {
                let view = view.clone();
                let block = block2::RcBlock::new(move |note: NonNull<AnyObject>| {
                    if let Some(view) = view.load() {
                        note_said(name, &view, note);
                    }
                });
                let _: *mut AnyObject = msg_send![center, addObserverForName: string(name), object: std::ptr::null_mut::<AnyObject>(), queue: std::ptr::null_mut::<AnyObject>(), usingBlock: &*block];
            }
        }
    }

    fn note_said(name: &str, view: &UIView, note: NonNull<AnyObject>) {
        let name = name.trim_start_matches("UIKeyboard").trim_end_matches("Notification");
        unsafe {
            let info: *mut AnyObject = msg_send![note.as_ptr(), userInfo];
            if info.is_null() {
                said(&format!("note {name} no-info {}", responders()));
                return;
            }
            let value: *mut AnyObject = msg_send![info, objectForKey: string("UIKeyboardFrameEndUserInfoKey")];
            let duration: *mut AnyObject = msg_send![info, objectForKey: string("UIKeyboardAnimationDurationUserInfoKey")];
            let duration: f64 = if duration.is_null() { -1.0 } else { msg_send![duration, doubleValue] };
            if value.is_null() {
                said(&format!("note {name} no-end duration={duration:.3} {}", responders()));
                return;
            }
            let end: CGRect = msg_send![value, CGRectValue];
            let bounds = view.bounds();
            let window: *mut AnyObject = msg_send![view, window];
            let (converted, overlap) = if window.is_null() {
                ("none".to_string(), "none".to_string())
            } else {
                let screen: *mut AnyObject = msg_send![window, screen];
                let space: *mut AnyObject = msg_send![screen, coordinateSpace];
                let c: CGRect = msg_send![view, convertRect: end, fromCoordinateSpace: space];
                let top = c.origin.y.max(bounds.origin.y);
                let bottom = (c.origin.y + c.size.height).min(bounds.origin.y + bounds.size.height);
                (rect(c), format!("{:.1}", (bottom - top).max(0.0)))
            };
            if overlap != "none" && overlap != "0.0" {
                SHOWN.set(true);
            }
            said(&format!("note {name} end_screen={} end_view={converted} overlap={overlap} bounds={} duration={duration:.3} {}", rect(end), rect(bounds), responders()));
        }
    }
}

/// Whether an export goes to the share sheet once written, rather than where the person chose: on the iPad.
pub const SHARE_SHEET: bool = cfg!(target_os = "ios");

/// Hands a file the app has just written to the share sheet (Save to Files, AirDrop, Mail, chat apps…). The iPad has
/// no save dialog: `cx.prompt_for_new_path` answers there with a temporary path, and once the file is written there
/// this offers it. A desktop build saved it where the person chose, so it does nothing.
///
/// An export with a copy for chats beside it (alcyo_export::share: a PNG beside an SVG, the MP4 beside the WebM video)
/// goes as one item that answers each target with what it takes: Save to Files, AirDrop and Mail get the file as
/// chosen, chat apps, Messages and the rest the copy (crate::share_sheet).
#[allow(dead_code)]
pub fn share_file(path: &std::path::Path) {
    #[cfg(target_os = "ios")]
    {
        let copy = alcyo_export::Kind::from_path(path).and_then(alcyo_export::share::friendly).map(|kind| alcyo_export::beside(path, kind)).filter(|p| p.is_file());
        if let Some(copy) = copy {
            match crate::share_sheet::share(path, &copy) {
                Ok(()) => return,
                Err(error) => eprintln!("could not offer {} with its copy for chats: {error:#}", path.display()),
            }
        }
        if let Err(error) = gpui_ios::share_file(path) {
            eprintln!("could not share {}: {error:#}", path.display());
        }
    }
    #[cfg(not(target_os = "ios"))]
    let _ = path;
}

/// How far from the left a bar along the top must start, at least `wanted`, to keep clear of iPadOS's window
/// controls in a windowed scene when they are up there with it (`top` to `bottom` of the bar).
pub fn clear_of_controls(window: &gpui_kit::Window, wanted: f32, top: f32, bottom: f32) -> f32 {
    match window_controls(window) {
        Some(r) if f32::from(r.origin.y) < bottom && f32::from(r.origin.y + r.size.height) > top && f32::from(r.origin.x) < wanted + 80.0 => wanted.max(f32::from(r.origin.x + r.size.width) + 8.0),
        _ => wanted,
    }
}

/// Where iPadOS draws a windowed scene's controls (the three dots, top left): a corner of the window to keep
/// clear of, besides the safe area. `None` in full screen, before iPadOS 26, and on the desktop.
#[allow(dead_code)]
pub fn window_controls(window: &gpui_kit::Window) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
    let _ = window;
    #[cfg(target_os = "ios")]
    {
        gpui_ios::window_controls_rect()
    }
    #[cfg(not(target_os = "ios"))]
    {
        None
    }
}

/// Calls `handler` with the number of fingers (2 or 3) when the iPad sees a two- or three-finger tap, for undo
/// and redo. The tap's touches are cancelled, so it is not also a click. A desktop build never calls it.
#[allow(dead_code)]
pub fn on_multi_finger_tap(cx: &mut gpui_kit::App, handler: impl FnMut(u8, &mut gpui_kit::App) + 'static) {
    #[cfg(target_os = "ios")]
    {
        let cx = cx.to_async();
        let handler = std::rc::Rc::new(std::cell::RefCell::new(handler));
        // UIKit calls back from its own run loop; handle the tap once that has unwound.
        gpui_ios::on_multi_finger_tap(move |fingers| {
            let handler = handler.clone();
            cx.spawn(async move |cx| cx.update(|cx| (handler.borrow_mut())(fingers, cx))).detach();
        });
    }
    #[cfg(not(target_os = "ios"))]
    let _ = (cx, handler);
}

/// Something done on the Apple Pencil itself.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PencilAction {
    /// A double tap on its side (Pencil 2 and Pro).
    DoubleTap,
    /// A squeeze (Pencil Pro, iPadOS 17.5 and later).
    Squeeze,
}

/// Calls `handler` when the Pencil is double-tapped or squeezed. A desktop build never calls it.
#[allow(dead_code)]
pub fn on_pencil_action(cx: &mut gpui_kit::App, handler: impl FnMut(PencilAction, &mut gpui_kit::App) + 'static) {
    #[cfg(target_os = "ios")]
    {
        let cx = cx.to_async();
        let handler = std::rc::Rc::new(std::cell::RefCell::new(handler));
        // UIKit calls back from its own run loop; handle the action once that has unwound.
        gpui_ios::on_pencil_action(move |action| {
            let action = match action {
                gpui_ios::PencilAction::DoubleTap => PencilAction::DoubleTap,
                gpui_ios::PencilAction::Squeeze => PencilAction::Squeeze,
            };
            let handler = handler.clone();
            cx.spawn(async move |cx| cx.update(|cx| (handler.borrow_mut())(action, cx))).detach();
        });
    }
    #[cfg(not(target_os = "ios"))]
    let _ = (cx, handler);
}

/// Whether the touch being handled comes from the Apple Pencil rather than a finger. Read it in a touch or
/// pointer handler, while the event is dispatched: it describes the touch being delivered.
///
/// On the iPad it is the touch's own type. On a desktop the mouse is what draws, so it counts as the Pencil,
/// unless started with `ALCYO_PENCIL_MOUSE=0`, a development aid that takes the mouse for a finger.
pub fn touch_is_pencil() -> bool {
    #[cfg(target_os = "ios")]
    {
        gpui_ios::current_touch_is_pencil()
    }
    #[cfg(not(target_os = "ios"))]
    {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(|| std::env::var("ALCYO_PENCIL_MOUSE").map_or(true, |v| v != "0"))
    }
}

/// Whether the Pencil may write into text fields now (scribble.rs): on the iPad, Scribble is on in Settings ›
/// Apple Pencil and UIKit expects handwriting rather than the keyboard. Never elsewhere.
pub fn scribble_expected() -> bool {
    #[cfg(target_os = "ios")]
    {
        objc2::MainThreadMarker::new().is_some_and(objc2_ui_kit::UIScribbleInteraction::isPencilInputExpected)
    }
    #[cfg(not(target_os = "ios"))]
    {
        false
    }
}

/// A second screen the room watches: on the iPad, a display on a cable or AirPlay.
#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)]
pub struct RoomDisplay {
    pub id: gpui_kit::DisplayId,
    /// What to call it; UIKit tells no more than that it is external.
    pub name: String,
    /// Its size in points.
    pub size: gpui_kit::Size<gpui_kit::Pixels>,
}

/// The room's display, if one is connected. Its coming and going is reported by `cx.observe_displays`.
///
/// A desktop build has none, unless started with `ALCYO_ROOM_DISPLAY=1`, a development aid that offers an
/// ordinary 1280×720 window in its place.
#[allow(dead_code)]
pub fn room_display(cx: &gpui_kit::App) -> Option<RoomDisplay> {
    #[cfg(target_os = "ios")]
    {
        let _ = cx;
        gpui_ios::external_display().map(|display| RoomDisplay {
            id: display.id,
            name: "External display".into(),
            size: display.size,
        })
    }
    #[cfg(not(target_os = "ios"))]
    {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if !*ON.get_or_init(|| std::env::var("ALCYO_ROOM_DISPLAY").is_ok_and(|v| v == "1")) {
            return None;
        }
        Some(RoomDisplay {
            id: cx.primary_display().map_or(gpui_kit::DisplayId::new(0), |display| display.id()),
            name: "Room display (development)".into(),
            size: gpui_kit::size(gpui_kit::px(1280.), gpui_kit::px(720.)),
        })
    }
}

/// Opens a window on the room's display showing the view `build` makes. On the iPad it fills the display,
/// takes no input, and closes by itself when the display goes away.
#[allow(dead_code)]
pub fn open_room_window<V: gpui_kit::Render>(
    cx: &mut gpui_kit::App,
    display: &RoomDisplay,
    build: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::Entity<V>,
) -> anyhow::Result<(gpui_kit::AnyWindowHandle, gpui_kit::Entity<V>)> {
    #[cfg(target_os = "ios")]
    let options = gpui_kit::WindowOptions { display_id: Some(display.id), ..Default::default() };
    #[cfg(not(target_os = "ios"))]
    let options = {
        let id = cx.find_display(display.id).map(|found| found.id());
        gpui_kit::WindowOptions {
            display_id: id,
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds::centered(id, display.size, cx))),
            titlebar: Some(gpui_kit::TitlebarOptions { title: Some(display.name.clone().into()), ..Default::default() }),
            focus: false,
            ..Default::default()
        }
    };
    gpui_kit::open_window(options, cx, build)
}

/// Holds the iPad's status bar, and the system's sheets and keyboard over the app, to the theme in use: light
/// text over the dark theme, dark over the light. `None` lets them follow the system's appearance again, as
/// the theme does then. A desktop build draws its own title bar, so it does nothing.
pub fn follow_theme(dark: Option<bool>) {
    #[cfg(target_os = "ios")]
    gpui_ios::set_interface_style(match dark {
        None => gpui_ios::InterfaceStyle::System,
        Some(false) => gpui_ios::InterfaceStyle::Light,
        Some(true) => gpui_ios::InterfaceStyle::Dark,
    });
    #[cfg(not(target_os = "ios"))]
    let _ = dark;
}
