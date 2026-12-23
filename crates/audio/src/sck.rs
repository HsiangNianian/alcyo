//! Hearing what the iPad plays, from iPadOS 27: ScreenCaptureKit, which came to iOS then. The system's
//! content-sharing picker (`SCContentSharingPicker`) asks the person what to share, and a stream
//! (`SCStream`) of the choice gives its sound (`SCStreamOutputType.audio`); its pictures are not asked for.
//! No extension, all in the app.
//!
//! The framework is opened when first wanted rather than linked, so the app builds with any SDK and starts on
//! iPadOS 17, which has no ScreenCaptureKit; [`available`] says whether this iPad has it. The microphone of
//! "both" is the app's own (listen.rs), mixed in as on a computer, rather than the picker's microphone switch,
//! which the person could leave off.

use crate::device_sound::{allowed, to_mono, Format};
use anyhow::{anyhow, bail, Result};
use objc2::encode::{Encode, Encoding};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, Bool, ClassBuilder, NSObject, Sel};
use objc2::{msg_send, sel, ClassType};
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

#[link(name = "CoreMedia", kind = "framework")]
extern "C" {
    fn CMSampleBufferGetFormatDescription(buffer: *mut c_void) -> *mut c_void;
    fn CMAudioFormatDescriptionGetStreamBasicDescription(format: *mut c_void) -> *const StreamDescription;
    fn CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
        buffer: *mut c_void,
        size_needed: *mut usize,
        list: *mut c_void,
        list_size: usize,
        structure_allocator: *const c_void,
        block_allocator: *const c_void,
        flags: u32,
        block: *mut *mut c_void,
    ) -> i32;
    fn CFRelease(cf: *const c_void);
}

extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
    fn dispatch_queue_create(label: *const c_char, attributes: *const c_void) -> *mut AnyObject;
    fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
}

/// AudioStreamBasicDescription.
#[repr(C)]
struct StreamDescription {
    rate: f64,
    format_id: u32,
    flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels: u32,
    bits: u32,
    reserved: u32,
}

/// NSOperatingSystemVersion: `{?=qqq}`.
#[repr(C)]
#[derive(Clone, Copy)]
struct OsVersion {
    major: isize,
    minor: isize,
    patch: isize,
}

// SAFETY: the layout and encoding of NSOperatingSystemVersion.
unsafe impl Encode for OsVersion {
    const ENCODING: Encoding = Encoding::Struct("?", &[isize::ENCODING, isize::ENCODING, isize::ENCODING]);
}

/// SCStreamOutputType.audio.
const OUTPUT_AUDIO: isize = 1;
/// kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment.
const ALIGNED: u32 = 1;
/// RTLD_LAZY.
const LAZY: i32 = 1;

fn class(name: &CStr) -> Option<&'static AnyClass> {
    AnyClass::get(name)
}

/// The iPadOS this is, by its major version.
fn ipados() -> u64 {
    let Some(info) = class(c"NSProcessInfo") else { return 0 };
    // SAFETY: documented Foundation getters.
    unsafe {
        let info: *mut AnyObject = msg_send![info, processInfo];
        let version: OsVersion = msg_send![info, operatingSystemVersion];
        version.major.max(0) as u64
    }
}

/// Whether this iPad can hear its own sound: iPadOS 27 or later, with ScreenCaptureKit and its picker there.
pub fn available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        let major = ipados();
        if major < crate::device_sound::FIRST_IPADOS {
            return false;
        }
        // SAFETY: opening a system framework by its path; it stays open.
        let opened = !unsafe { dlopen(c"/System/Library/Frameworks/ScreenCaptureKit.framework/ScreenCaptureKit".as_ptr(), LAZY) }.is_null();
        allowed(major, opened && class(c"SCContentSharingPicker").is_some() && class(c"SCStream").is_some())
    })
}

/// Run `work` on the main thread, as UIKit's picker wants.
fn on_main(work: impl FnOnce() + Send + 'static) {
    extern "C" fn run(context: *mut c_void) {
        // SAFETY: made by Box::into_raw below, and run once.
        let work = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce() + Send>>()) };
        work();
    }
    let work: Box<Box<dyn FnOnce() + Send>> = Box::new(Box::new(work));
    // SAFETY: the main queue lives as long as the program; the context is handed over to `run`.
    unsafe { dispatch_async_f(&_dispatch_main_q, Box::into_raw(work).cast(), run) };
}

/// An object to hand to the main thread: the objects used there are thread-safe or only used there.
struct Handed(*mut AnyObject);
// SAFETY: see above; each is retained while handed.
unsafe impl Send for Handed {}

/// What the picker said.
enum Picked {
    Filter(Handed),
    Cancelled,
    Failed(String),
}

/// Where the stream's sound goes: turned to mono, brought to 16 kHz, and pushed on.
struct Sink {
    push: Box<dyn FnMut(Vec<f32>) + Send>,
    rate: f64,
    position: f64,
}

static PICKED: Mutex<Option<Sender<Picked>>> = Mutex::new(None);
static SINK: Mutex<Option<Sink>> = Mutex::new(None);
static STOPPED: AtomicBool = AtomicBool::new(false);

fn described(error: *mut AnyObject) -> String {
    if error.is_null() {
        return String::new();
    }
    // SAFETY: an NSError, whose description is an NSString.
    unsafe {
        let text: *mut AnyObject = msg_send![error, localizedDescription];
        let utf8: *const c_char = if text.is_null() { std::ptr::null() } else { msg_send![text, UTF8String] };
        if utf8.is_null() { String::new() } else { CStr::from_ptr(utf8).to_string_lossy().into_owned() }
    }
}

fn picked(what: Picked) {
    if let Some(tx) = PICKED.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = tx.send(what);
    }
}

// The picker's observer, the stream's output and its delegate, as one class.
extern "C-unwind" fn did_update(_: &AnyObject, _: Sel, _: *mut AnyObject, filter: *mut AnyObject, _: *mut AnyObject) {
    // SAFETY: the filter the picker handed over, retained to be handed on; taken back by whoever takes it.
    if let Some(filter) = unsafe { Retained::retain(filter) } {
        picked(Picked::Filter(Handed(Retained::into_raw(filter))));
    }
}
extern "C-unwind" fn did_cancel(_: &AnyObject, _: Sel, _: *mut AnyObject, _: *mut AnyObject) {
    picked(Picked::Cancelled);
}
extern "C-unwind" fn start_failed(_: &AnyObject, _: Sel, error: *mut AnyObject) {
    picked(Picked::Failed(described(error)));
}
extern "C-unwind" fn did_stop(_: &AnyObject, _: Sel, _: *mut AnyObject, _: *mut AnyObject) {
    STOPPED.store(true, Ordering::Relaxed);
}
extern "C-unwind" fn did_output(_: &AnyObject, _: Sel, _: *mut AnyObject, buffer: *mut c_void, kind: isize) {
    if kind != OUTPUT_AUDIO || buffer.is_null() {
        return;
    }
    let Some((format, mono)) = read(buffer) else { return };
    let mut sink = SINK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sink) = sink.as_mut() else { return };
    if sink.rate != format.rate {
        (sink.rate, sink.position) = (format.rate, 0.0);
    }
    // As listen.rs's Resample: the nearest sample at every step of the ratio.
    let ratio = format.rate / f64::from(crate::SAMPLE_RATE);
    let mut out = Vec::with_capacity((mono.len() as f64 / ratio) as usize + 1);
    while (sink.position as usize) < mono.len() {
        out.push(mono[sink.position as usize]);
        sink.position += ratio;
    }
    sink.position -= mono.len() as f64;
    (sink.push)(out);
}

/// A sample buffer's sound, as mono at its own rate.
fn read(buffer: *mut c_void) -> Option<(Format, Vec<f32>)> {
    // SAFETY: Core Media's documented getters on a buffer the stream handed over for this call; the list is
    // read within the size Core Media said, and the block buffer released.
    unsafe {
        let description = CMAudioFormatDescriptionGetStreamBasicDescription(CMSampleBufferGetFormatDescription(buffer)).as_ref()?;
        let format = Format::of(description.rate, description.format_id, description.flags, description.channels, description.bits)?;
        let mut needed = 0usize;
        CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(buffer, &mut needed, std::ptr::null_mut(), 0, std::ptr::null(), std::ptr::null(), ALIGNED, std::ptr::null_mut());
        if needed < 8 {
            return None;
        }
        let mut list = vec![0u64; needed.div_ceil(8)];
        let mut block = std::ptr::null_mut();
        let status = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(buffer, std::ptr::null_mut(), list.as_mut_ptr().cast(), needed, std::ptr::null(), std::ptr::null(), ALIGNED, &mut block);
        if status != 0 {
            return None;
        }
        // AudioBufferList: a count, then buffers of {channels: u32, size: u32, data: pointer}, from byte 8.
        let base = list.as_ptr().cast::<u8>();
        let count = (*base.cast::<u32>()) as usize;
        let mut buffers = vec![];
        for i in 0..count {
            let at = 8 + i * 16;
            if at + 16 > needed {
                break;
            }
            let size = *base.add(at + 4).cast::<u32>() as usize;
            let data = *base.add(at + 8).cast::<*const u8>();
            if !data.is_null() {
                buffers.push(std::slice::from_raw_parts(data, size));
            }
        }
        let mono = to_mono(&format, &buffers);
        if !block.is_null() {
            CFRelease(block);
        }
        Some((format, mono))
    }
}

fn capture_class() -> &'static AnyClass {
    static CLASS: OnceLock<usize> = OnceLock::new();
    let made = *CLASS.get_or_init(|| {
        let mut builder = ClassBuilder::new(c"AlcyoDeviceSound", NSObject::class()).expect("the class is made once");
        for protocol in [c"SCContentSharingPickerObserver", c"SCStreamOutput", c"SCStreamDelegate"] {
            if let Some(protocol) = AnyProtocol::get(protocol) {
                builder.add_protocol(protocol);
            }
        }
        // SAFETY: each function's arguments match the selector's declaration in ScreenCaptureKit.
        unsafe {
            builder.add_method(sel!(contentSharingPicker:didUpdateWithFilter:forStream:), did_update as extern "C-unwind" fn(_, _, _, _, _));
            builder.add_method(sel!(contentSharingPicker:didCancelForStream:), did_cancel as extern "C-unwind" fn(_, _, _, _));
            builder.add_method(sel!(contentSharingPickerStartDidFailWithError:), start_failed as extern "C-unwind" fn(_, _, _));
            builder.add_method(sel!(stream:didOutputSampleBuffer:ofType:), did_output as extern "C-unwind" fn(_, _, _, _, _));
            builder.add_method(sel!(stream:didStopWithError:), did_stop as extern "C-unwind" fn(_, _, _, _));
        }
        builder.register() as *const AnyClass as usize
    });
    // SAFETY: a registered class lives as long as the program.
    unsafe { &*(made as *const AnyClass) }
}

/// The picker, shown for the person to choose what to share, with this observer; or put away.
fn picker(observer: Handed, show: bool) {
    on_main(move || {
        // The whole of it is moved here, not its pointer alone, which is not Send.
        let observer = observer;
        // SAFETY: retained to be handed here, and released when this ends.
        let Some(observer) = (unsafe { Retained::from_raw(observer.0) }) else { return };
        let Some(picker) = class(c"SCContentSharingPicker") else { return };
        // SAFETY: documented ScreenCaptureKit calls on the main thread; the observer was retained to be handed here.
        unsafe {
            let picker: *mut AnyObject = msg_send![picker, sharedPicker];
            if show {
                // The microphone is the app's own, so the picker's switch for it is not offered where it can be hidden.
                if let Some(configuration) = class(c"SCContentSharingPickerConfiguration") {
                    let configuration: Retained<AnyObject> = msg_send![configuration, new];
                    let can: Bool = msg_send![&*configuration, respondsToSelector: sel!(setShowsMicrophoneControl:)];
                    if can.as_bool() {
                        let _: () = msg_send![&*configuration, setShowsMicrophoneControl: Bool::NO];
                    }
                    let _: () = msg_send![picker, setDefaultConfiguration: &*configuration];
                }
                let _: () = msg_send![picker, addObserver: &*observer];
                let _: () = msg_send![picker, setActive: Bool::YES];
                let _: () = msg_send![picker, present];
            } else {
                let _: () = msg_send![picker, removeObserver: &*observer];
                let _: () = msg_send![picker, setActive: Bool::NO];
            }
        }
    });
}

/// A stream of the iPad's sound, until dropped.
pub struct Capture {
    stream: Retained<AnyObject>,
    capture: Retained<AnyObject>,
}

impl Capture {
    /// The person stopped sharing, from the status bar's red mark, or the system ended it.
    pub fn stopped(&self) -> bool {
        STOPPED.load(Ordering::Relaxed)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // SAFETY: documented; a nil completion handler is allowed.
        unsafe {
            let _: () = msg_send![&*self.stream, stopCaptureWithCompletionHandler: std::ptr::null::<block2::Block<dyn Fn(*mut AnyObject)>>()];
        }
        *SINK.lock().unwrap_or_else(|e| e.into_inner()) = None;
        picker(Handed(Retained::into_raw(self.capture.clone())), false);
    }
}

/// How long to wait for the sharing picker before giving up (prevents indefinite hang if resumed in background).
const PICKER_TIMEOUT: Duration = Duration::from_secs(90);

/// Ask the person what to share, then hear it, handing each piece to `push` as 16 kHz mono. Waits for the
/// picker, giving up when `stop` is set or after [`PICKER_TIMEOUT`]; fails when the person cancels.
pub fn start(stop: &AtomicBool, push: impl FnMut(Vec<f32>) + Send + 'static) -> Result<Capture> {
    if !available() {
        bail!("this iPad cannot hear its own sound: it needs iPadOS 27 or later");
    }
    STOPPED.store(false, Ordering::Relaxed);
    let (tx, rx) = channel();
    *PICKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    // SAFETY: a new instance of the class made above.
    let capture: Retained<AnyObject> = unsafe { msg_send![capture_class(), new] };
    picker(Handed(Retained::into_raw(capture.clone())), true);
    let started = std::time::Instant::now();
    let filter = loop {
        if stop.load(Ordering::Relaxed) {
            picker(Handed(Retained::into_raw(capture.clone())), false);
            bail!("listening stopped while choosing what to share");
        }
        if started.elapsed() >= PICKER_TIMEOUT {
            match rx.try_recv() {
                Ok(Picked::Filter(filter)) => break filter,
                Ok(Picked::Cancelled) => {
                    picker(Handed(Retained::into_raw(capture.clone())), false);
                    bail!("sharing was cancelled");
                }
                Ok(Picked::Failed(why)) => {
                    picker(Handed(Retained::into_raw(capture.clone())), false);
                    bail!("the sharing picker failed: {why}");
                }
                Err(_) => {
                    picker(Handed(Retained::into_raw(capture.clone())), false);
                    bail!("timed out waiting for the sharing picker");
                }
            }
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Picked::Filter(filter)) => break filter,
            Ok(Picked::Cancelled) => {
                picker(Handed(Retained::into_raw(capture.clone())), false);
                bail!("sharing was cancelled");
            }
            Ok(Picked::Failed(why)) => {
                picker(Handed(Retained::into_raw(capture.clone())), false);
                bail!("the sharing picker failed: {why}");
            }
            Err(_) => {}
        }
    };
    // SAFETY: the retained filter is taken back here and released when this ends.
    let filter = unsafe { Retained::from_raw(filter.0) }.ok_or_else(|| anyhow!("the picker gave no content"))?;
    *SINK.lock().unwrap_or_else(|e| e.into_inner()) = Some(Sink { push: Box::new(push), rate: 0.0, position: 0.0 });
    let failed = |e: anyhow::Error| {
        *SINK.lock().unwrap_or_else(|e| e.into_inner()) = None;
        picker(Handed(Retained::into_raw(capture.clone())), false);
        e
    };
    // SAFETY: documented ScreenCaptureKit initializers and setters; every object is kept while used.
    unsafe {
        let configuration: Retained<AnyObject> = msg_send![class(c"SCStreamConfiguration").ok_or_else(|| failed(anyhow!("no stream configuration")))?, new];
        let _: () = msg_send![&*configuration, setCapturesAudio: Bool::YES];
        let _: () = msg_send![&*configuration, setSampleRate: 48_000isize];
        let _: () = msg_send![&*configuration, setChannelCount: 1isize];
        // Alcyo's own sound (a replay) is not the meeting's.
        let _: () = msg_send![&*configuration, setExcludesCurrentProcessAudio: Bool::YES];
        // Pictures are not used: as small as the stream allows.
        let _: () = msg_send![&*configuration, setWidth: 2isize];
        let _: () = msg_send![&*configuration, setHeight: 2isize];
        let stream: Allocated<AnyObject> = msg_send![class(c"SCStream").ok_or_else(|| failed(anyhow!("no stream")))?, alloc];
        let stream: Option<Retained<AnyObject>> = msg_send![stream, initWithFilter: &*filter, configuration: &*configuration, delegate: &*capture];
        let stream = stream.ok_or_else(|| failed(anyhow!("the stream could not be made")))?;
        let queue = dispatch_queue_create(c"app.alcyo.device-sound".as_ptr(), std::ptr::null());
        let mut error: *mut AnyObject = std::ptr::null_mut();
        let added: Bool = msg_send![&*stream, addStreamOutput: &*capture, type: OUTPUT_AUDIO, sampleHandlerQueue: queue, error: &mut error];
        if !added.as_bool() {
            return Err(failed(anyhow!("the stream would not give its sound: {}", described(error))));
        }
        let (done_tx, done_rx) = channel::<std::result::Result<(), String>>();
        let done = block2::RcBlock::new(move |error: *mut AnyObject| {
            let _ = done_tx.send(if error.is_null() { Ok(()) } else { Err(described(error)) });
        });
        let _: () = msg_send![&*stream, startCaptureWithCompletionHandler: &*done];
        match done_rx.recv_timeout(Duration::from_secs(15)) {
            Ok(Ok(())) => Ok(Capture { stream, capture }),
            Ok(Err(why)) => Err(failed(anyhow!("the stream did not start: {why}"))),
            Err(_) => Err(failed(anyhow!("the stream did not start in time"))),
        }
    }
}
