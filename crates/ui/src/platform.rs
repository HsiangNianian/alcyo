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
/// that is not there, and the panel stays raised over it ([`keyboard_put_away`]). Nor does a tap bring the keyboard
/// back, for GPUI's view or any view made first responder after the tap; a system text field that is first responder
/// before the tap does.
///
/// So, on iPadOS 26 and later, at the next turn after the on-screen keyboard went, spread out as it was
/// ([`keyboard_spread_out`]: not the frames left over, a hardware keyboard's bar or a floating keyboard), while GPUI's
/// view is still first responder and the focused field is one the person can type into (not masked, disabled or
/// read-only) and can be seen, an
/// empty, invisible system text field (apple/keyboard_standby.swift) is put over that field alone and made first
/// responder, GPUI's view letting go as if dismissed, its focus and text as they were. There is no keyboard while it
/// waits ([`keyboard_standing_by`]), and it follows the field as the window is drawn ([`keyboard_standby_follow`]). The
/// person's tap on the field lands on it and the keyboard comes; as it comes, GPUI asks for the keyboard again, at the
/// next turn, and its view takes the keys back ([`keyboard_standby_shown`]). It goes once the field goes, is covered,
/// or loses the focus, when the scene leaves the foreground or the Pencil touches it, and with this; a hardware
/// keyboard's key pressed on it gives GPUI's view the keys back there and then, the key going on to it. Where it cannot
/// be put (before iPadOS 26, no such field), GPUI is told the keyboard was dismissed instead, as before.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub struct KeyboardWatch {
    #[cfg(target_os = "ios")]
    observers: Vec<objc2::rc::Retained<objc2::runtime::AnyObject>>,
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
        let cx = cx.to_async();
        let seen = view.clone();
        // How high the keyboard reached when it last showed for GPUI's view, for the stand-in to know it again.
        let shown = block2::RcBlock::new(move |posted: std::ptr::NonNull<AnyObject>| {
            let Some(view) = seen.load() else { return };
            // SAFETY: posted on the main thread, as UIKit posts the keyboard's notifications.
            unsafe { keyboard::shown(&view, posted) };
        });
        let block = block2::RcBlock::new(move |posted: std::ptr::NonNull<AnyObject>| {
            let Some(loaded) = view.load() else { return };
            // SAFETY: posted on the main thread, as UIKit posts the keyboard's notifications.
            let Some(height) = (unsafe { keyboard::put_away(&loaded, posted) }) else { return };
            let view = view.clone();
            // After, not now: the notification can come while the app is being updated.
            cx.spawn(async move |cx| {
                let field = cx.update_window(handle, |_, window, _| crate::scribble::typing_field(window)).ok().flatten();
                // Out of GPUI's update: the responders change in UIKit.
                let waiting = match (field, view.load()) {
                    (Some((key, frame)), Some(view)) => keyboard::standby::begin(&view, handle, cx.clone(), key, frame, height),
                    _ => false,
                };
                if !waiting {
                    let _ = cx.update_window(handle, |_, window, _| window.dismiss_virtual_keyboard());
                }
            })
            .detach();
        });
        let (hidden, showed) = (std::ffi::CString::new("UIKeyboardDidHideNotification").unwrap_or_default(), std::ffi::CString::new("UIKeyboardDidShowNotification").unwrap_or_default());
        // SAFETY: on the main thread, as the window is drawn; the centre keeps its own copy of each block.
        let observers: Vec<Retained<AnyObject>> = unsafe {
            let center: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
            let hidden: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: hidden.as_ptr()];
            let showed: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: showed.as_ptr()];
            let hidden: Option<Retained<AnyObject>> = msg_send![center, addObserverForName: hidden, object: std::ptr::null_mut::<AnyObject>(), queue: std::ptr::null_mut::<AnyObject>(), usingBlock: &*block];
            let showed: Option<Retained<AnyObject>> = msg_send![center, addObserverForName: showed, object: std::ptr::null_mut::<AnyObject>(), queue: std::ptr::null_mut::<AnyObject>(), usingBlock: &*shown];
            hidden.into_iter().chain(showed).collect()
        };
        Some(KeyboardWatch { observers })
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
        keyboard::standby::end();
        // SAFETY: on the main thread, where the window that kept them goes; the observers as the centre gave them.
        unsafe {
            let center: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
            for observer in self.observers.drain(..) {
                let _: () = msg_send![center, removeObserver: &*observer];
            }
        }
    }
}

/// How tall, at least, the on-screen keyboard is spread out along the screen's foot ([`keyboard_spread_out`]): above
/// the frames UIKit leaves over once it is put away (185, 71 points) and a hardware keyboard's bar, below any keyboard.
const KEYBOARD_SPREAD: f32 = 240.0;

/// Whether a keyboard shown `width` by `height` points, on a screen `screen_width` points wide, is the on-screen
/// keyboard spread out along the screen's foot, the one the stand-in brings back once put away ([`KeyboardWatch`]):
/// as wide as the screen (not floating) and [`KEYBOARD_SPREAD`] tall.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub fn keyboard_spread_out(width: f32, height: f32, screen_width: f32) -> bool {
    screen_width > 0.0 && width >= screen_width - 1.0 && height >= KEYBOARD_SPREAD
}

/// How much of a keyboard about to show, while the stand-in waits ([`KeyboardWatch`]), must reach up the view, as part
/// of the keyboard that was put away, for it to be the keyboard rather than a frame UIKit leaves over (185 points).
const STANDBY_KEYBOARD: f32 = 0.8;

/// What the stand-in does with a keyboard about to show ([`keyboard_standby_shown`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub enum StandbyShown {
    /// Not the keyboard: it waits on.
    Wait,
    /// The keyboard the person's tap asked for: GPUI's view takes the keys back.
    HandBack,
    /// A keyboard nobody tapped for: it ends, and the keyboard with it.
    End,
}

/// What the stand-in does with a keyboard about to show that reaches `covered` up the view, touched since it began or
/// not, the keyboard put away having reached `put_away`.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub fn keyboard_standby_shown(touched: bool, covered: f32, put_away: f32) -> StandbyShown {
    if put_away.is_nan() || put_away <= 0.0 || covered < put_away * STANDBY_KEYBOARD {
        StandbyShown::Wait
    } else if touched {
        StandbyShown::HandBack
    } else {
        StandbyShown::End
    }
}

/// Whether the keyboard was put away and the stand-in waits on the field in `window` ([`KeyboardWatch`]): no keyboard
/// covers anything then, whatever frame UIKit has left. Always false off the iPad.
pub fn keyboard_standing_by(window: &gpui_kit::Window) -> bool {
    #[cfg(target_os = "ios")]
    {
        keyboard::standby::standing_by(window.window_handle())
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = window;
        false
    }
}

/// Keeps the stand-in waiting in `window` over its field, as that is drawn, and ends it once the field goes, is
/// covered or loses the focus ([`KeyboardWatch`]). Call it as the window renders; it does nothing off the iPad.
pub fn keyboard_standby_follow(window: &gpui_kit::Window) {
    #[cfg(target_os = "ios")]
    keyboard::standby::follow(window);
    #[cfg(not(target_os = "ios"))]
    let _ = window;
}

/// Ends the keyboard stand-in immediately, if one is waiting (e.g. as Scribble starts writing in a field).
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub(crate) fn end_keyboard_standby() {
    #[cfg(target_os = "ios")]
    keyboard::standby::end();
}

/// Attaches the passive Apple Pencil pressure observer to `window`'s view on the iPad, once.
pub fn install_pencil_force(window: &gpui_kit::Window) {
    #[cfg(target_os = "ios")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
        let RawWindowHandle::UiKit(raw) = handle.as_raw() else { return };
        extern "C" {
            fn alcyo_pencil_force_install(view: *mut std::ffi::c_void);
        }
        // SAFETY: GPUI's window handle on the iPad is its UIView, alive while the window is; called on main thread.
        unsafe { alcyo_pencil_force_install(raw.ui_view.as_ptr()) };
    }
    #[cfg(not(target_os = "ios"))]
    let _ = window;
}

/// Normalized Apple Pencil force (`0.0..=1.0`) during an active Pencil touch on the iPad; `None` for fingers,
/// mouse, or non-iOS platforms.
pub fn touch_force() -> Option<f32> {
    #[cfg(target_os = "ios")]
    {
        extern "C" {
            fn alcyo_pencil_force() -> f32;
        }
        // SAFETY: plain main-thread read returning -1.0 or 0.0..=1.0.
        let force = unsafe { alcyo_pencil_force() };
        (force >= 0.0).then(|| force.clamp(0.0, 1.0))
    }
    #[cfg(not(target_os = "ios"))]
    {
        None
    }
}

#[cfg(target_os = "ios")]
mod keyboard {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_core_foundation::CGRect;
    use objc2_ui_kit::UIView;
    use std::cell::Cell;
    use std::ptr::NonNull;

    thread_local! {
        /// How far up the view the keyboard reached when it last showed for GPUI's view, spread out, until it is put away;
        /// 0 after any other.
        static SHOWN: Cell<f32> = const { Cell::new(0.0) };
    }

    /// Whether GPUI's text input view (gpui-pre-ios's GPUITextInputView, one of `view`'s own subviews) is first
    /// responder: not the stand-in, nor any other view.
    fn input_first(view: &UIView) -> bool {
        view.subviews().iter().any(|sub| sub.class().name().to_bytes() == b"GPUITextInputView" && sub.isFirstResponder())
    }

    /// Notes how far up `view` the keyboard reaches as it shows (UIKeyboardDidShow, `posted`) for GPUI's view, spread
    /// out ([`super::keyboard_spread_out`]); any other keyboard shown for it (the frames left over, a hardware
    /// keyboard's bar, a floating one) leaves nothing to bring back.
    ///
    /// # Safety
    /// On the main thread, with `posted` a notification UIKit posted.
    pub(super) unsafe fn shown(view: &UIView, posted: NonNull<AnyObject>) {
        if !input_first(view) {
            return;
        }
        if let Some(end) = unsafe { frame(view, posted, "UIKeyboardFrameEndUserInfoKey") } {
            let bottom = (view.bounds().origin.y + view.bounds().size.height) as f32;
            let spread = super::keyboard_spread_out(end.size.width as f32, end.size.height as f32, unsafe { screen_width(view) });
            SHOWN.set(if spread { (bottom - end.origin.y as f32).max(0.0) } else { 0.0 });
        }
    }

    /// How wide `view`'s screen is, in points; 0 where it is not on one.
    unsafe fn screen_width(view: &UIView) -> f32 {
        unsafe {
            let window: *mut AnyObject = msg_send![view, window];
            if window.is_null() {
                return 0.0;
            }
            let screen: *mut AnyObject = msg_send![window, screen];
            if screen.is_null() {
                return 0.0;
            }
            let bounds: CGRect = msg_send![screen, bounds];
            bounds.size.width as f32
        }
    }

    /// [`super::keyboard_put_away`] for a UIKeyboardDidHide notification `posted` and the window's `view`: when it was
    /// put away, how far up the view it reached when it last showed (its own frames as it goes say less), or 0 when
    /// that is not known.
    ///
    /// # Safety
    /// On the main thread, with `posted` a notification UIKit posted.
    pub(super) unsafe fn put_away(view: &UIView, posted: NonNull<AnyObject>) -> Option<f32> {
        unsafe {
            let app: *mut AnyObject = msg_send![class!(UIApplication), sharedApplication];
            // UIApplicationStateActive.
            let active = !app.is_null() && {
                let state: isize = msg_send![app, applicationState];
                state == 0
            };
            let first = input_first(view);
            let end = frame(view, posted, "UIKeyboardFrameEndUserInfoKey")?;
            let bottom = (view.bounds().origin.y + view.bounds().size.height) as f32;
            if !super::keyboard_put_away(active, first, end.origin.y as f32, bottom) {
                return None;
            }
            Some(SHOWN.replace(0.0))
        }
    }

    /// The keyboard's frame in `view` under `key` (its end frame, or where it began).
    unsafe fn frame(view: &UIView, posted: NonNull<AnyObject>, key: &str) -> Option<CGRect> {
        unsafe {
            let info: *mut AnyObject = msg_send![posted.as_ptr(), userInfo];
            if info.is_null() {
                return None;
            }
            let key = std::ffi::CString::new(key).unwrap_or_default();
            let key: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: key.as_ptr()];
            let value: *mut AnyObject = msg_send![info, objectForKey: key];
            if value.is_null() {
                return None;
            }
            let rect: CGRect = msg_send![value, CGRectValue];
            let window: *mut AnyObject = msg_send![view, window];
            if window.is_null() {
                return None;
            }
            let screen: *mut AnyObject = msg_send![window, screen];
            let space: *mut AnyObject = msg_send![screen, coordinateSpace];
            Some(msg_send![view, convertRect: rect, fromCoordinateSpace: space])
        }
    }

    /// The stand-in that waits for the tap on a field once the keyboard was put away (apple/keyboard_standby.swift),
    /// as Rust keeps it: for which window and field, how far the keyboard put away reached, whether GPUI was asked
    /// for the keyboard back.
    pub(super) mod standby {
        use std::cell::RefCell;
        use std::ffi::c_void;

        use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp, Window};
        use objc2_ui_kit::UIView;

        extern "C" {
            fn alcyo_keys_standby_begin(view: *mut c_void, x: f64, y: f64, width: f64, height: f64, shown: *const c_void, passes: *const c_void, keyed: *const c_void) -> bool;
            fn alcyo_keys_standby_place(x: f64, y: f64, width: f64, height: f64);
            fn alcyo_keys_standby_end();
            fn alcyo_keys_standby_active() -> bool;
        }

        struct Standby {
            window: AnyWindowHandle,
            cx: AsyncApp,
            key: u64,
            put_away: f32,
            /// GPUI was asked for the keyboard back.
            handed: bool,
        }

        thread_local! {
            static STANDBY: RefCell<Option<Standby>> = const { RefCell::new(None) };
        }

        fn active() -> bool {
            // SAFETY: a plain call, on the main thread.
            unsafe { alcyo_keys_standby_active() }
        }

        /// Puts the stand-in over field `key`'s `frame` in `view`, GPUI's view of `window`, the keyboard put away having
        /// reached `put_away`; false when it was not. Call it outside GPUI's updates: the responders change, and UIKit
        /// may post of the keyboard as they do.
        pub(in crate::platform) fn begin(view: &UIView, window: AnyWindowHandle, cx: AsyncApp, key: u64, (x, y, width, height): (f32, f32, f32, f32), put_away: f32) -> bool {
            if put_away <= 0.0 || (STANDBY.with_borrow(Option::is_some) && active()) {
                return false;
            }
            // Kept before it begins: a keyboard shown for it as it becomes first responder is told then.
            STANDBY.set(Some(Standby { window, cx, key, put_away, handed: false }));
            let (shown, passes, keyed) = (shown as extern "C" fn(f64, bool) as *const c_void, passes as extern "C" fn() -> bool as *const c_void, keyed as extern "C" fn() -> bool as *const c_void);
            // SAFETY: on the main thread, `view` alive across the call; the functions live as long as the program.
            let began = unsafe { alcyo_keys_standby_begin(view as *const UIView as *mut c_void, x.into(), y.into(), width.into(), height.into(), shown, passes, keyed) };
            if !began {
                STANDBY.set(None);
            }
            began
        }

        /// Told by the stand-in of a keyboard about to show: from UIKit, outside GPUI's updates. GPUI is asked for the
        /// keyboard, or the stand-in ended, at the next turn.
        extern "C" fn shown(covered: f64, touched: bool) {
            let Some((window, cx, key, put_away)) = STANDBY.with_borrow(|s| s.as_ref().filter(|s| !s.handed).map(|s| (s.window, s.cx.clone(), s.key, s.put_away))) else {
                return;
            };
            match crate::platform::keyboard_standby_shown(touched, covered as f32, put_away) {
                crate::platform::StandbyShown::Wait => {}
                crate::platform::StandbyShown::HandBack => {
                    handed();
                    // GPUI's view becomes first responder as the keyboard comes, and the stand-in lets go.
                    cx.spawn(async move |cx| {
                        if !hand_back(window, cx, key) {
                            end();
                        }
                    })
                    .detach();
                }
                crate::platform::StandbyShown::End => cx.spawn(async move |_| end()).detach(),
            }
        }

        /// Asked by the stand-in as a hardware keyboard's key is pressed on it, from UIKit, outside GPUI's updates: GPUI
        /// asks for the keyboard back there and then, so that key goes on to GPUI's view; whether it did. Nothing of the
        /// key is known here.
        extern "C" fn keyed() -> bool {
            let Some((window, mut cx, key)) = STANDBY.with_borrow(|s| s.as_ref().filter(|s| !s.handed).map(|s| (s.window, s.cx.clone(), s.key))) else {
                return false;
            };
            let back = hand_back(window, &mut cx, key);
            if back {
                handed();
            }
            back
        }

        /// GPUI asks for the keyboard in `window` again, only for field `key`, the one the stand-in waited on, still
        /// focused; whether it did.
        fn hand_back(window: AnyWindowHandle, cx: &mut AsyncApp, key: u64) -> bool {
            cx.update_window(window, |_, window, _| {
                let same = crate::scribble::typing_field(window).is_some_and(|(at, _)| at == key);
                if same {
                    window.request_virtual_keyboard();
                }
                same
            })
            .unwrap_or(false)
        }

        /// GPUI was asked for the keyboard back: the stand-in no longer waits for it.
        fn handed() {
            STANDBY.with_borrow_mut(|s| {
                if let Some(s) = s {
                    s.handed = true;
                }
            });
        }

        /// Asked by the stand-in before it passes text on to GPUI's view: only while the field it waits on is the one
        /// focused, as last drawn, so nothing goes to a field focused since. From UIKit, outside GPUI's updates.
        extern "C" fn passes() -> bool {
            let key = STANDBY.with_borrow(|s| s.as_ref().map(|s| s.key));
            key.is_some_and(|key| crate::scribble::focused_field() == Some(key))
        }

        /// Ends the stand-in, if one waits. Outside GPUI's updates, as `begin`.
        pub(in crate::platform) fn end() {
            STANDBY.set(None);
            // SAFETY: a plain call, on the main thread.
            unsafe { alcyo_keys_standby_end() }
        }

        pub(in crate::platform) fn standing_by(window: AnyWindowHandle) -> bool {
            STANDBY.with_borrow(|s| s.as_ref().is_some_and(|s| s.window == window && !s.handed)) && active()
        }

        /// Looks at the field once the frame being drawn is: the field's place in it, and its hitboxes, are known then.
        pub(in crate::platform) fn follow(window: &Window) {
            let handle = window.window_handle();
            if STANDBY.with_borrow(|s| s.as_ref().is_some_and(|s| s.window == handle)) {
                window.on_next_frame(check);
            }
        }

        /// Keeps the stand-in over its field, or ends it once the field went, is covered or lost the focus, or the
        /// stand-in let go (GPUI's view took the keys back, the scene left the front, ...).
        fn check(window: &mut Window, cx: &mut App) {
            let Some(key) = STANDBY.with_borrow(|s| s.as_ref().map(|s| s.key)) else { return };
            match crate::scribble::typing_field(window) {
                Some((at, (x, y, width, height))) if at == key && active() => {
                    // SAFETY: a plain call, on the main thread; it only moves the stand-in.
                    unsafe { alcyo_keys_standby_place(x.into(), y.into(), width.into(), height.into()) }
                }
                // At the next turn: GPUI's window is being updated.
                _ => cx.spawn(async move |_| end()).detach(),
            }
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

/// Outcome of a StoreKit 2 purchase attempt for `app.alcyo.board.unlock.full`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(any(target_os = "macos", target_os = "ios")), allow(dead_code))]
pub enum IapPurchaseOutcome {
    Purchased(Option<String>),
    Cancelled,
    Pending,
    Error(String),
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod storekit {
    use super::IapPurchaseOutcome;
    use std::ffi::{c_char, CStr};
    use std::sync::{Mutex, OnceLock};

    type EntitlementListener = Box<dyn Fn(bool, Option<String>) + Send + Sync>;
    type PurchaseDone = Box<dyn FnOnce(IapPurchaseOutcome) + Send>;
    type RestoreDone = Box<dyn FnOnce(bool, Option<String>) + Send>;

    static LISTENER: OnceLock<Mutex<Option<EntitlementListener>>> = OnceLock::new();
    static PURCHASE_CB: OnceLock<Mutex<Option<PurchaseDone>>> = OnceLock::new();
    static RESTORE_CB: OnceLock<Mutex<Option<RestoreDone>>> = OnceLock::new();

    extern "C" {
        fn alcyo_iap_available() -> bool;
        fn alcyo_iap_start_listener(callback: extern "C" fn(bool, *const c_char));
        fn alcyo_iap_purchase(callback: extern "C" fn(i32, *const c_char));
        fn alcyo_iap_restore(callback: extern "C" fn(bool, *const c_char));
    }

    unsafe fn opt_cstr(ptr: *const c_char) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(ptr) }.to_str().ok().map(str::to_string)
    }

    extern "C" fn on_entitlement(unlocked: bool, tx_id: *const c_char) {
        let tx_id = unsafe { opt_cstr(tx_id) };
        if let Some(lock) = LISTENER.get() {
            if let Ok(guard) = lock.lock() {
                if let Some(cb) = guard.as_ref() {
                    cb(unlocked, tx_id);
                }
            }
        }
    }

    extern "C" fn on_purchase(code: i32, message: *const c_char) {
        let msg = unsafe { opt_cstr(message) };
        let outcome = match code {
            0 => IapPurchaseOutcome::Purchased(msg),
            1 => IapPurchaseOutcome::Cancelled,
            2 => IapPurchaseOutcome::Pending,
            _ => IapPurchaseOutcome::Error(msg.unwrap_or_else(|| "Purchase failed.".into())),
        };
        if let Some(lock) = PURCHASE_CB.get() {
            if let Ok(mut guard) = lock.lock() {
                if let Some(cb) = guard.take() {
                    cb(outcome);
                }
            }
        }
    }

    extern "C" fn on_restore(unlocked: bool, tx_id: *const c_char) {
        let tx_id = unsafe { opt_cstr(tx_id) };
        if let Some(lock) = RESTORE_CB.get() {
            if let Ok(mut guard) = lock.lock() {
                if let Some(cb) = guard.take() {
                    cb(unlocked, tx_id);
                }
            }
        }
    }

    pub(super) fn available() -> bool {
        unsafe { alcyo_iap_available() }
    }

    pub(super) fn start_listener(handler: impl Fn(bool, Option<String>) + Send + Sync + 'static) {
        let lock = LISTENER.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = lock.lock() {
            *guard = Some(Box::new(handler));
        }
        unsafe { alcyo_iap_start_listener(on_entitlement) };
    }

    pub(super) fn purchase(done: impl FnOnce(IapPurchaseOutcome) + Send + 'static) {
        let lock = PURCHASE_CB.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = lock.lock() {
            if guard.is_some() {
                drop(guard);
                done(IapPurchaseOutcome::Error("A purchase is already in progress.".into()));
                return;
            }
            *guard = Some(Box::new(done));
        }
        unsafe { alcyo_iap_purchase(on_purchase) };
    }

    pub(super) fn restore(done: impl FnOnce(bool, Option<String>) + Send + 'static) {
        let lock = RESTORE_CB.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = lock.lock() {
            if guard.is_some() {
                drop(guard);
                done(false, None);
                return;
            }
            *guard = Some(Box::new(done));
        }
        unsafe { alcyo_iap_restore(on_restore) };
    }
}

/// Whether StoreKit 2 in-app purchases are available on this platform and device.
pub fn iap_available() -> bool {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        storekit::available()
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    {
        false
    }
}

/// Check `Transaction.currentEntitlements` and subscribe to `Transaction.updates` on Apple platforms.
/// No-op on Linux and Windows.
pub fn iap_start_listener(handler: impl Fn(bool, Option<String>) + Send + Sync + 'static) {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    storekit::start_listener(handler);
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    let _ = handler;
}

/// Start the StoreKit 2 purchase flow for the one-time Full Unlock product.
pub fn iap_purchase(done: impl FnOnce(IapPurchaseOutcome) + Send + 'static) {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    storekit::purchase(done);
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    done(IapPurchaseOutcome::Error("In-app purchases are not available on this platform.".into()));
}

/// Sync with the App Store and report whether Full Unlock is currently entitled.
pub fn iap_restore(done: impl FnOnce(bool, Option<String>) + Send + 'static) {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    storekit::restore(done);
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    done(false, None);
}
