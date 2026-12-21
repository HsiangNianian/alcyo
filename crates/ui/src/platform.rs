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
        let cx = cx.to_async();
        let block = block2::RcBlock::new(move |posted: std::ptr::NonNull<AnyObject>| {
            let Some(view) = view.load() else { return };
            // SAFETY: posted on the main thread, as UIKit posts the keyboard's notifications.
            if unsafe { keyboard::put_away(&view, posted) } {
                // Told after, not now: the notification can come while the app is being updated.
                cx.spawn(async move |cx| {
                    let _ = cx.update_window(handle, |_, window, _| window.dismiss_virtual_keyboard());
                })
                .detach();
            }
        });
        let name = std::ffi::CString::new("UIKeyboardDidHideNotification").unwrap_or_default();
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
            let Some(end) = end_frame(view, posted) else { return false };
            let bounds = view.bounds();
            super::keyboard_put_away(active, first, end.origin.y as f32, (bounds.origin.y + bounds.size.height) as f32)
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
