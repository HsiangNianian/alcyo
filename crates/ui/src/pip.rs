//! The iPad's Picture in Picture window, which is how an iPad app shows something over other apps: the board,
//! drawn on the CPU (crates/export/src/float.rs) and handed to the system as video frames through an
//! `AVSampleBufferDisplayLayer` (iOS 15 and later). The system draws the window and its buttons; its play and
//! pause are listening's (`FromPip`). Elsewhere there is no such window, and [`Pip::new`] gives none.
//!
//! The window may only start from something the person did: the Float button, or, when they turned it on,
//! leaving Alcyo while it listens, which the system does itself (`canStartPictureInPictureAutomaticallyFromInline`).

/// What the window asks of the app, or tells it.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub enum FromPip {
    /// Its play button: listen again.
    Play,
    /// Its pause button: stop listening for now.
    Pause,
    /// It is on screen, or no longer.
    Shown(bool),
    /// It could not start.
    Failed(String),
}

#[cfg(target_os = "ios")]
pub use ios::{supported, Pip};

#[cfg(not(target_os = "ios"))]
pub use elsewhere::{supported, Pip};

#[cfg(not(target_os = "ios"))]
mod elsewhere {
    use super::FromPip;

    /// No system floating window here: the desktop's is a window of the app's own.
    pub fn supported() -> bool {
        false
    }

    pub struct Pip;

    impl Pip {
        pub fn new() -> Option<Self> {
            None
        }
        pub fn start(&self) -> bool {
            false
        }
        pub fn stop(&self) {}
        pub fn active(&self) -> bool {
            false
        }
        pub fn visible(&self) -> bool {
            false
        }
        pub fn set_auto(&self, _on: bool) {}
        pub fn set_listening(&self, _on: bool) {}
        pub fn show(&self, _frame: &tiny_skia::Pixmap) {}
        pub fn events(&self) -> Vec<FromPip> {
            vec![]
        }
        pub fn app_active() -> bool {
            true
        }
    }
}

#[cfg(target_os = "ios")]
mod ios {
    use super::FromPip;
    use objc2::encode::{Encode, Encoding, RefEncode};
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, Bool, ClassBuilder, NSObject, Sel};
    use objc2::{msg_send, sel, ClassType};
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::{Mutex, OnceLock};

    #[link(name = "AVKit", kind = "framework")]
    #[link(name = "AVFoundation", kind = "framework")]
    #[link(name = "CoreMedia", kind = "framework")]
    #[link(name = "CoreVideo", kind = "framework")]
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFAllocatorDefault: *const c_void;
        static kCFBooleanTrue: *const c_void;
        static kCVPixelBufferIOSurfacePropertiesKey: *const c_void;
        static kCMSampleAttachmentKey_DisplayImmediately: *const c_void;
        static AVLayerVideoGravityResizeAspect: *const AnyObject;
        static kCMTimeInvalid: CMTime;
        fn CFRelease(cf: *const c_void);
        fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
        fn CFDictionarySetValue(dict: *const c_void, key: *const c_void, value: *const c_void);
        fn CVPixelBufferCreate(allocator: *const c_void, width: usize, height: usize, format: u32, attributes: *const c_void, out: *mut *mut c_void) -> i32;
        fn CVPixelBufferLockBaseAddress(buffer: *mut c_void, flags: u64) -> i32;
        fn CVPixelBufferUnlockBaseAddress(buffer: *mut c_void, flags: u64) -> i32;
        fn CVPixelBufferGetBaseAddress(buffer: *mut c_void) -> *mut u8;
        fn CVPixelBufferGetBytesPerRow(buffer: *mut c_void) -> usize;
        fn CVPixelBufferGetHeight(buffer: *mut c_void) -> usize;
        fn CMVideoFormatDescriptionCreateForImageBuffer(allocator: *const c_void, buffer: *mut c_void, out: *mut *mut c_void) -> i32;
        fn CMSampleBufferCreateReadyWithImageBuffer(allocator: *const c_void, buffer: *mut c_void, format: *mut c_void, timing: *const SampleTiming, out: *mut *mut c_void) -> i32;
        fn CMSampleBufferGetSampleAttachmentsArray(buffer: *mut c_void, create: u8) -> *const c_void;
        fn CMClockGetHostTimeClock() -> *mut c_void;
        fn CMClockGetTime(clock: *mut c_void) -> CMTime;
    }

    /// Core Media's time: `{?=qiIq}`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CMTime {
        value: i64,
        timescale: i32,
        flags: u32,
        epoch: i64,
    }

    // SAFETY: the layout above is CMTime's, and this its encoding.
    unsafe impl Encode for CMTime {
        const ENCODING: Encoding = Encoding::Struct("?", &[i64::ENCODING, i32::ENCODING, u32::ENCODING, i64::ENCODING]);
    }
    unsafe impl RefEncode for CMTime {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
    }

    /// `{?={?=qiIq}{?=qiIq}}`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CMTimeRange {
        start: CMTime,
        duration: CMTime,
    }

    // SAFETY: as for CMTime.
    unsafe impl Encode for CMTimeRange {
        const ENCODING: Encoding = Encoding::Struct("?", &[CMTime::ENCODING, CMTime::ENCODING]);
    }
    unsafe impl RefEncode for CMTimeRange {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
    }

    /// `CMVideoDimensions`: `{?=ii}`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Dimensions {
        width: i32,
        height: i32,
    }

    // SAFETY: as for CMTime.
    unsafe impl Encode for Dimensions {
        const ENCODING: Encoding = Encoding::Struct("?", &[i32::ENCODING, i32::ENCODING]);
    }

    #[repr(C)]
    struct SampleTiming {
        duration: CMTime,
        presentation: CMTime,
        decode: CMTime,
    }

    /// kCMTimeFlags_Valid with kCMTimeFlags_PositiveInfinity, and with kCMTimeFlags_NegativeInfinity.
    const PLUS_INFINITY: CMTime = CMTime { value: 0, timescale: 0, flags: 1 | 4, epoch: 0 };
    const MINUS_INFINITY: CMTime = CMTime { value: 0, timescale: 0, flags: 1 | 8, epoch: 0 };
    /// kCVPixelFormatType_32BGRA.
    const BGRA: u32 = u32::from_be_bytes(*b"BGRA");
    /// AVQueuedSampleBufferRenderingStatusFailed.
    const RENDERING_FAILED: isize = 2;
    /// UIViewAutoresizingFlexibleWidth | UIViewAutoresizingFlexibleHeight.
    const FILL: usize = 2 | 16;

    /// What the delegate's callbacks, which have no state of their own, read and say: whether listening (the
    /// window's button shows pause then), whether the window is on screen, and where to send what happens.
    static LISTENING: AtomicBool = AtomicBool::new(false);
    static SHOWN: AtomicBool = AtomicBool::new(false);
    static EVENTS: OnceLock<Mutex<Option<Sender<FromPip>>>> = OnceLock::new();

    fn tell(event: FromPip) {
        if let Some(Some(tx)) = EVENTS.get().map(|m| m.lock().unwrap_or_else(|e| e.into_inner()).clone()) {
            let _ = tx.send(event);
        }
    }

    fn class(name: &std::ffi::CStr) -> Option<&'static AnyClass> {
        AnyClass::get(name)
    }

    /// Whether this iPad can show a Picture in Picture window at all.
    pub fn supported() -> bool {
        let Some(controller) = class(c"AVPictureInPictureController") else { return false };
        // SAFETY: a documented class method, taking nothing.
        let on: Bool = unsafe { msg_send![controller, isPictureInPictureSupported] };
        on.as_bool()
    }

    // The delegate's methods. Each runs on the main thread, as AVKit calls them there.
    extern "C-unwind" fn set_playing(_: &AnyObject, _: Sel, _: *mut AnyObject, playing: Bool) {
        tell(if playing.as_bool() { FromPip::Play } else { FromPip::Pause });
    }
    /// Live: no start, no end, so the window shows no scrubber and no skipping.
    extern "C-unwind" fn time_range(_: &AnyObject, _: Sel, _: *mut AnyObject) -> CMTimeRange {
        CMTimeRange { start: MINUS_INFINITY, duration: PLUS_INFINITY }
    }
    extern "C-unwind" fn is_paused(_: &AnyObject, _: Sel, _: *mut AnyObject) -> Bool {
        Bool::new(!LISTENING.load(Ordering::Relaxed))
    }
    extern "C-unwind" fn render_size(_: &AnyObject, _: Sel, _: *mut AnyObject, _: Dimensions) {}
    extern "C-unwind" fn skip(_: &AnyObject, _: Sel, _: *mut AnyObject, _: CMTime, done: &block2::Block<dyn Fn()>) {
        done.call(());
    }
    extern "C-unwind" fn did_start(_: &AnyObject, _: Sel, _: *mut AnyObject) {
        SHOWN.store(true, Ordering::Relaxed);
        tell(FromPip::Shown(true));
    }
    extern "C-unwind" fn did_stop(_: &AnyObject, _: Sel, _: *mut AnyObject) {
        SHOWN.store(false, Ordering::Relaxed);
        tell(FromPip::Shown(false));
    }
    extern "C-unwind" fn failed(_: &AnyObject, _: Sel, _: *mut AnyObject, error: *mut AnyObject) {
        let said = if error.is_null() {
            String::new()
        } else {
            // SAFETY: an NSError, whose description is an NSString.
            unsafe {
                let text: *mut AnyObject = msg_send![error, localizedDescription];
                let utf8: *const std::ffi::c_char = if text.is_null() { std::ptr::null() } else { msg_send![text, UTF8String] };
                if utf8.is_null() { String::new() } else { std::ffi::CStr::from_ptr(utf8).to_string_lossy().into_owned() }
            }
        };
        tell(FromPip::Failed(said));
    }
    /// Back in the app from the window's button: the app is already as it was, so it is restored at once.
    extern "C-unwind" fn restore(_: &AnyObject, _: Sel, _: *mut AnyObject, done: &block2::Block<dyn Fn(Bool)>) {
        done.call((Bool::YES,));
    }

    /// The delegate for the content source's playback and the controller: one class, made once.
    fn delegate_class() -> &'static AnyClass {
        static CLASS: OnceLock<usize> = OnceLock::new();
        let made = *CLASS.get_or_init(|| {
            let mut builder = ClassBuilder::new(c"AlcyoPipDelegate", NSObject::class()).expect("the delegate class is made once");
            for protocol in [c"AVPictureInPictureSampleBufferPlaybackDelegate", c"AVPictureInPictureControllerDelegate"] {
                if let Some(protocol) = AnyProtocol::get(protocol) {
                    builder.add_protocol(protocol);
                }
            }
            // SAFETY: each function's arguments and return match the selector's declaration in AVKit.
            unsafe {
                builder.add_method(sel!(pictureInPictureController:setPlaying:), set_playing as extern "C-unwind" fn(_, _, _, _));
                builder.add_method(sel!(pictureInPictureControllerTimeRangeForPlayback:), time_range as extern "C-unwind" fn(_, _, _) -> _);
                builder.add_method(sel!(pictureInPictureControllerIsPlaybackPaused:), is_paused as extern "C-unwind" fn(_, _, _) -> _);
                builder.add_method(sel!(pictureInPictureController:didTransitionToRenderSize:), render_size as extern "C-unwind" fn(_, _, _, _));
                builder.add_method(sel!(pictureInPictureController:skipByInterval:completionHandler:), skip as extern "C-unwind" fn(_, _, _, _, _));
                builder.add_method(sel!(pictureInPictureControllerDidStartPictureInPicture:), did_start as extern "C-unwind" fn(_, _, _));
                builder.add_method(sel!(pictureInPictureControllerDidStopPictureInPicture:), did_stop as extern "C-unwind" fn(_, _, _));
                builder.add_method(sel!(pictureInPictureController:failedToStartPictureInPictureWithError:), failed as extern "C-unwind" fn(_, _, _, _));
                builder.add_method(sel!(pictureInPictureController:restoreUserInterfaceForPictureInPictureStopWithCompletionHandler:), restore as extern "C-unwind" fn(_, _, _, _));
            }
            builder.register() as *const AnyClass as usize
        });
        // SAFETY: a registered class lives as long as the program.
        unsafe { &*(made as *const AnyClass) }
    }

    /// A view whose own layer is the display layer, so it follows the view's size.
    fn view_class() -> Option<&'static AnyClass> {
        extern "C-unwind" fn layer_class(_: &AnyClass, _: Sel) -> *const AnyClass {
            class(c"AVSampleBufferDisplayLayer").map_or(std::ptr::null(), |c| c as *const AnyClass)
        }
        static CLASS: OnceLock<usize> = OnceLock::new();
        let made = *CLASS.get_or_init(|| {
            let Some(view) = class(c"UIView") else { return 0 };
            let Some(mut builder) = ClassBuilder::new(c"AlcyoPipView", view) else { return 0 };
            // SAFETY: +layerClass takes nothing and gives a class.
            unsafe { builder.add_class_method(sel!(layerClass), layer_class as extern "C-unwind" fn(_, _) -> _) };
            builder.register() as *const AnyClass as usize
        });
        // SAFETY: as above.
        (made != 0).then(|| unsafe { &*(made as *const AnyClass) })
    }

    /// The app's window on its own screen (not an external display's).
    fn app_window() -> Option<Retained<AnyObject>> {
        // SAFETY: documented UIKit getters, on the main thread.
        unsafe {
            let app: *mut AnyObject = msg_send![class(c"UIApplication")?, sharedApplication];
            let scenes: Retained<AnyObject> = msg_send![app, connectedScenes];
            let scenes: Retained<AnyObject> = msg_send![&*scenes, allObjects];
            let count: usize = msg_send![&*scenes, count];
            let window_scene = class(c"UIWindowScene")?;
            for i in 0..count {
                let scene: *mut AnyObject = msg_send![&*scenes, objectAtIndex: i];
                let is_window_scene: Bool = msg_send![scene, isKindOfClass: window_scene];
                if !is_window_scene.as_bool() {
                    continue;
                }
                let key: Option<Retained<AnyObject>> = msg_send![scene, keyWindow];
                if key.is_some() {
                    return key;
                }
            }
            None
        }
    }

    /// The window: its display layer, in a view behind the app's own (where it is on screen, for the system, and
    /// hidden by the board), and the controller.
    pub struct Pip {
        view: Retained<AnyObject>,
        layer: Retained<AnyObject>,
        controller: Retained<AnyObject>,
        /// The controller holds its delegate weakly.
        _delegate: Retained<AnyObject>,
        events: Receiver<FromPip>,
    }

    impl Pip {
        /// Made while the app is on screen, as its layer must be in the app's window. None where this iPad has
        /// no Picture in Picture, or the window cannot be found.
        pub fn new() -> Option<Self> {
            if !supported() {
                return None;
            }
            // The window needs the audio session the app records in: playback with recording, active.
            if let Err(e) = alcyo_audio::record_session() {
                eprintln!("floating board: {e:#}");
            }
            let (tx, events) = channel();
            *EVENTS.get_or_init(|| Mutex::new(None)).lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
            let window = app_window()?;
            // SAFETY: documented UIKit and AVKit initializers and setters, on the main thread, each object kept.
            unsafe {
                let bounds: objc2_core_foundation_rect::CGRect = msg_send![&*window, bounds];
                let view: Allocated<AnyObject> = msg_send![view_class()?, alloc];
                let view: Retained<AnyObject> = msg_send![view, initWithFrame: bounds];
                let _: () = msg_send![&*view, setAutoresizingMask: FILL];
                let _: () = msg_send![&*view, setUserInteractionEnabled: Bool::NO];
                let layer: Retained<AnyObject> = msg_send![&*view, layer];
                let _: () = msg_send![&*layer, setVideoGravity: AVLayerVideoGravityResizeAspect];
                let _: () = msg_send![&*window, insertSubview: &*view, atIndex: 0isize];

                let delegate: Retained<AnyObject> = msg_send![delegate_class(), new];
                let source: Allocated<AnyObject> = msg_send![class(c"AVPictureInPictureControllerContentSource")?, alloc];
                let source: Retained<AnyObject> = msg_send![source, initWithSampleBufferDisplayLayer: &*layer, playbackDelegate: &*delegate];
                let controller: Allocated<AnyObject> = msg_send![class(c"AVPictureInPictureController")?, alloc];
                let controller: Option<Retained<AnyObject>> = msg_send![controller, initWithContentSource: &*source];
                let controller = controller?;
                let _: () = msg_send![&*controller, setDelegate: &*delegate];
                let _: () = msg_send![&*controller, setRequiresLinearPlayback: Bool::YES];
                let _: () = msg_send![&*controller, setCanStartPictureInPictureAutomaticallyFromInline: Bool::NO];
                Some(Self { view, layer, controller, _delegate: delegate, events })
            }
        }

        /// Open the window, as the person asked: false when the system cannot now (another app's window is up,
        /// or it is not ready yet).
        pub fn start(&self) -> bool {
            // SAFETY: documented getters and the start method, on the main thread.
            unsafe {
                let possible: Bool = msg_send![&*self.controller, isPictureInPicturePossible];
                if !possible.as_bool() {
                    return false;
                }
                let _: () = msg_send![&*self.controller, startPictureInPicture];
            }
            true
        }

        pub fn stop(&self) {
            // SAFETY: documented, on the main thread.
            unsafe {
                let _: () = msg_send![&*self.controller, stopPictureInPicture];
            }
        }

        /// The window is open.
        pub fn active(&self) -> bool {
            // SAFETY: a documented getter.
            let on: Bool = unsafe { msg_send![&*self.controller, isPictureInPictureActive] };
            on.as_bool() || SHOWN.load(Ordering::Relaxed)
        }

        /// The window is open and not put aside by the system (FaceTime's own window takes its place): only then
        /// are frames worth drawing.
        pub fn visible(&self) -> bool {
            // SAFETY: a documented getter.
            let suspended: Bool = unsafe { msg_send![&*self.controller, isPictureInPictureSuspended] };
            self.active() && !suspended.as_bool()
        }

        /// Let the system open the window when the app is left, while it listens and the person asked for it.
        pub fn set_auto(&self, on: bool) {
            // SAFETY: a documented setter.
            unsafe {
                let _: () = msg_send![&*self.controller, setCanStartPictureInPictureAutomaticallyFromInline: Bool::new(on)];
            }
        }

        /// Whether listening, which the window's play and pause button shows.
        pub fn set_listening(&self, on: bool) {
            if LISTENING.swap(on, Ordering::Relaxed) != on {
                // SAFETY: documented, on the main thread.
                unsafe {
                    let _: () = msg_send![&*self.controller, invalidatePlaybackState];
                }
            }
        }

        /// Put a frame up: copied into a pixel buffer, wrapped as a sample to show at once, and queued.
        pub fn show(&self, frame: &tiny_skia::Pixmap) {
            // SAFETY: Core Video and Core Media's documented creators, each result checked and released once; the
            // buffer is written only while locked, within its rows.
            unsafe {
                let attributes: Retained<AnyObject> = {
                    let empty: Retained<AnyObject> = msg_send![class(c"NSDictionary").expect("Foundation"), dictionary];
                    msg_send![class(c"NSDictionary").expect("Foundation"), dictionaryWithObject: &*empty, forKey: kCVPixelBufferIOSurfacePropertiesKey as *const AnyObject]
                };
                let mut buffer = std::ptr::null_mut();
                if CVPixelBufferCreate(kCFAllocatorDefault, frame.width() as usize, frame.height() as usize, BGRA, Retained::as_ptr(&attributes).cast(), &mut buffer) != 0 || buffer.is_null() {
                    return;
                }
                if CVPixelBufferLockBaseAddress(buffer, 0) == 0 {
                    let stride = CVPixelBufferGetBytesPerRow(buffer);
                    let rows = CVPixelBufferGetHeight(buffer);
                    let base = CVPixelBufferGetBaseAddress(buffer);
                    if !base.is_null() {
                        alcyo_export::float::write_bgra(frame, std::slice::from_raw_parts_mut(base, stride * rows), stride);
                    }
                    CVPixelBufferUnlockBaseAddress(buffer, 0);
                }
                let mut format = std::ptr::null_mut();
                if CMVideoFormatDescriptionCreateForImageBuffer(kCFAllocatorDefault, buffer, &mut format) != 0 || format.is_null() {
                    CFRelease(buffer);
                    return;
                }
                let timing = SampleTiming { duration: kCMTimeInvalid, presentation: CMClockGetTime(CMClockGetHostTimeClock()), decode: kCMTimeInvalid };
                let mut sample = std::ptr::null_mut();
                let made = CMSampleBufferCreateReadyWithImageBuffer(kCFAllocatorDefault, buffer, format, &timing, &mut sample);
                CFRelease(format);
                CFRelease(buffer);
                if made != 0 || sample.is_null() {
                    return;
                }
                let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, 1);
                if !attachments.is_null() {
                    CFDictionarySetValue(CFArrayGetValueAtIndex(attachments, 0), kCMSampleAttachmentKey_DisplayImmediately, kCFBooleanTrue);
                }
                // From iPadOS 17 the layer's renderer takes the frames; the layer itself did before.
                let responds: Bool = msg_send![&*self.layer, respondsToSelector: sel!(sampleBufferRenderer)];
                let renderer: Retained<AnyObject> = if responds.as_bool() { msg_send![&*self.layer, sampleBufferRenderer] } else { self.layer.clone() };
                let status: isize = msg_send![&*renderer, status];
                if status == RENDERING_FAILED {
                    let _: () = msg_send![&*renderer, flush];
                }
                let _: () = msg_send![&*renderer, enqueueSampleBuffer: sample as *mut AnyObject];
                CFRelease(sample);
            }
        }

        /// What the window asked or said since last time.
        pub fn events(&self) -> Vec<FromPip> {
            self.events.try_iter().collect()
        }

        /// Whether the app is the one on screen (not in the background, where only the open window is drawn for).
        pub fn app_active() -> bool {
            // SAFETY: documented getters, on the main thread.
            unsafe {
                let Some(app) = class(c"UIApplication") else { return true };
                let app: *mut AnyObject = msg_send![app, sharedApplication];
                let state: isize = msg_send![app, applicationState];
                state == 0
            }
        }
    }

    impl Drop for Pip {
        fn drop(&mut self) {
            // SAFETY: documented, on the main thread.
            unsafe {
                let _: () = msg_send![&*self.controller, stopPictureInPicture];
                let _: () = msg_send![&*self.view, removeFromSuperview];
            }
        }
    }

    /// CGRect, for the window's bounds, without a crate for one type.
    mod objc2_core_foundation_rect {
        use objc2::encode::{Encode, Encoding};

        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct CGRect {
            pub x: f64,
            pub y: f64,
            pub w: f64,
            pub h: f64,
        }

        // SAFETY: CGRect's layout on a 64-bit iPad: `{CGRect={CGPoint=dd}{CGSize=dd}}`.
        unsafe impl Encode for CGRect {
            const ENCODING: Encoding = Encoding::Struct("CGRect", &[Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]), Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING])]);
        }
    }
}
