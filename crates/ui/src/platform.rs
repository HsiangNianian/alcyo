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

/// QA only (qa/pad-handwriting-sim, reverted after): with ALCYO_KEYBOARD_LOG=1, the keyboard as the iPad layout saw it,
/// written to Documents/keyboard.log when it changes, and the keyboard's notifications as they come. Geometry only.
pub fn keyboard_log(window: &gpui_kit::Window, reported: f32, guide: Option<f32>, safe_bottom: f32, shown: f32) {
    #[cfg(target_os = "ios")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if !keyboard_log::on() {
            return;
        }
        let Some(RawWindowHandle::UiKit(handle)) = HasWindowHandle::window_handle(window).ok().map(|h| h.as_raw()) else {
            return;
        };
        // SAFETY: GPUI's window handle on the iPad is its UIView, alive while the window is.
        let Some(view) = (unsafe { objc2::rc::Retained::retain(handle.ui_view.as_ptr().cast::<objc2_ui_kit::UIView>()) }) else {
            return;
        };
        keyboard_log::layout(&view, reported, guide, safe_bottom, shown);
    }
    #[cfg(not(target_os = "ios"))]
    let _ = (window, reported, guide, safe_bottom, shown);
}

#[cfg(target_os = "ios")]
mod keyboard_log {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_core_foundation::CGRect;
    use objc2_ui_kit::UIView;
    use std::cell::{Cell, RefCell};
    use std::io::Write;
    use std::ptr::NonNull;
    use std::sync::OnceLock;
    use std::time::Instant;

    /// The most lines one run writes, and the most the file grows to over every run.
    const MOST_LINES: usize = 3000;
    const MOST_BYTES: u64 = 512 * 1024;
    const NAMES: [&str; 4] = ["UIKeyboardWillChangeFrameNotification", "UIKeyboardDidChangeFrameNotification", "UIKeyboardWillHideNotification", "UIKeyboardDidHideNotification"];

    thread_local! {
        static INSTALLED: Cell<bool> = const { Cell::new(false) };
        static LAST: RefCell<String> = const { RefCell::new(String::new()) };
        static WRITTEN: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn on() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| std::env::var("ALCYO_KEYBOARD_LOG").is_ok_and(|v| v == "1"))
    }

    fn write(line: &str) {
        static START: OnceLock<Instant> = OnceLock::new();
        let start = *START.get_or_init(Instant::now);
        if WRITTEN.with(|n| n.replace(n.get() + 1)) >= MOST_LINES {
            return;
        }
        let Some(home) = std::env::var_os("HOME") else { return };
        let dir = std::path::Path::new(&home).join("Documents");
        let path = dir.join("keyboard.log");
        if std::fs::metadata(&path).is_ok_and(|m| m.len() >= MOST_BYTES) {
            return;
        }
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(file, "{:.3} {line}", start.elapsed().as_secs_f64());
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

    pub(super) fn layout(view: &Retained<UIView>, reported: f32, guide: Option<f32>, safe_bottom: f32, shown: f32) {
        install(view);
        let bounds = view.bounds();
        let frame = view.keyboardLayoutGuide().layoutFrame();
        let line = format!(
            "layout reported={reported:.1} guide={} guide_frame={} safe_bottom={safe_bottom:.1} bounds={} shown={shown:.1}",
            guide.map_or("none".to_string(), |g| format!("{g:.1}")),
            rect(frame),
            rect(bounds)
        );
        if LAST.with(|last| last.replace(line.clone()) != line) {
            write(&line);
        }
    }

    fn install(view: &Retained<UIView>) {
        if INSTALLED.with(|done| done.replace(true)) {
            return;
        }
        write("launch");
        unsafe {
            let center: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
            for name in NAMES {
                let view = view.clone();
                let block = block2::RcBlock::new(move |note: NonNull<AnyObject>| note_said(name, &view, note));
                let _: *mut AnyObject = msg_send![center, addObserverForName: string(name), object: std::ptr::null_mut::<AnyObject>(), queue: std::ptr::null_mut::<AnyObject>(), usingBlock: &*block];
            }
        }
    }

    /// A keyboard notification: its end frame on the screen, that frame in the view, and how much of the view's height
    /// they share; the animation's length.
    fn note_said(name: &str, view: &UIView, note: NonNull<AnyObject>) {
        unsafe {
            let info: *mut AnyObject = msg_send![note.as_ptr(), userInfo];
            if info.is_null() {
                write(&format!("note {name} no-info"));
                return;
            }
            let value: *mut AnyObject = msg_send![info, objectForKey: string("UIKeyboardFrameEndUserInfoKey")];
            let duration: *mut AnyObject = msg_send![info, objectForKey: string("UIKeyboardAnimationDurationUserInfoKey")];
            let duration: f64 = if duration.is_null() { -1.0 } else { msg_send![duration, doubleValue] };
            if value.is_null() {
                write(&format!("note {name} no-end duration={duration:.3}"));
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
            write(&format!("note {name} end_screen={} end_view={converted} overlap={overlap} bounds={} duration={duration:.3}", rect(end), rect(bounds)));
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
