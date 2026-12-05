//! What is listened to: a microphone, the sound the computer is playing (the other side of an online
//! meeting), or both at once, mixed into one stream of 16 kHz mono.
//!
//! The computer's sound is a PulseAudio or PipeWire output's monitor on Linux, a WASAPI loopback on
//! Windows, and on a Mac (14.6 and later) a CoreAudio tap: in each case cpal opens it as an input. An iPad
//! hears what it plays from iPadOS 27, through ScreenCaptureKit (sck.rs), and before that not at all.

use crate::SAMPLE_RATE;
use anyhow::{anyhow, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// The most of the computer's sound held back for the microphone to be mixed with, a quarter of a
/// second: past it the oldest goes, so two clocks drifting apart never pile up a delay.
const MAX_LAG: usize = SAMPLE_RATE as usize / 4;

/// Where what is heard comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Listen {
    /// The room, through a microphone.
    #[default]
    Microphone,
    /// What the computer plays: the other side of an online meeting.
    Computer,
    /// Both, mixed.
    Both,
}

impl Listen {
    /// What this device can be set to listen to. An iPad shows all three, its own sound only usable from iPadOS 27
    /// ([`Listen::usable`]).
    pub fn available() -> &'static [Listen] {
        &[Self::Microphone, Self::Computer, Self::Both]
    }

    /// Whether this device can listen this way now: a computer always; an iPad to what it plays only from iPadOS 27.
    pub fn usable(self) -> bool {
        self == Self::Microphone || device_sound()
    }

    /// From a saved setting: "microphone", "computer" or "both"; anything else, or a source this device
    /// cannot hear, is the microphone.
    pub fn from_setting(setting: &str) -> Self {
        let listen = match setting {
            "computer" => Self::Computer,
            "both" => Self::Both,
            _ => Self::Microphone,
        };
        if listen.usable() { listen } else { Self::Microphone }
    }

    pub fn setting(self) -> &'static str {
        match self {
            Self::Microphone => "microphone",
            Self::Computer => "computer",
            Self::Both => "both",
        }
    }

    pub fn microphone(self) -> bool {
        self != Self::Computer
    }

    pub fn computer(self) -> bool {
        self != Self::Microphone
    }
}

/// Whether this device can hear the sound it plays: a computer can; an iPad from iPadOS 27, through
/// ScreenCaptureKit.
pub fn device_sound() -> bool {
    #[cfg(target_os = "ios")]
    return crate::sck::available();
    #[cfg(not(target_os = "ios"))]
    true
}

/// What to listen to, and through which devices: each by its id, or None for the system's default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sources {
    pub listen: Listen,
    pub microphone: Option<String>,
    pub computer: Option<String>,
}

/// Something that went less than to plan, while listening goes on.
#[derive(Clone, Debug, PartialEq)]
pub enum Warning {
    /// The chosen microphone is not connected, so the default one listens.
    MicrophoneGone,
    /// The chosen sound output is not connected, so the default one's sound is heard.
    ComputerGone,
    /// The computer's sound could not be heard, so only the microphone is.
    ComputerFailed(String),
    /// Nothing has come from the iPad's own sound since it started: a meeting app may keep its voices from being
    /// recorded.
    DeviceSilent,
    /// The iPad stopped sharing its sound (its red mark in the status bar was tapped), so the microphone goes on alone.
    DeviceStopped,
}

/// A microphone, or a sound output whose sound can be heard.
#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    /// Stable across runs, for saving the choice.
    pub id: String,
    pub name: String,
}

fn host() -> cpal::Host {
    #[cfg(target_os = "linux")]
    return cpal::host_from_id(cpal::HostId::PulseAudio).unwrap_or_else(|_| cpal::default_host());
    #[cfg(not(target_os = "linux"))]
    cpal::default_host()
}

fn id(device: &cpal::Device) -> Option<String> {
    Some(device.id().ok()?.to_string())
}

/// A PulseAudio source that is an output's monitor rather than a microphone.
fn is_monitor(id: &str) -> bool {
    id.ends_with(".monitor")
}

fn listed(devices: impl Iterator<Item = cpal::Device>, keep: impl Fn(&str) -> bool) -> Vec<Input> {
    devices.filter_map(|d| Some(Input { id: id(&d)?, name: d.to_string() })).filter(|i| keep(&i.id)).collect()
}

/// The microphones connected now.
pub fn microphones() -> Vec<Input> {
    let Ok(devices) = host().input_devices() else { return vec![] };
    listed(devices, |id| !is_monitor(id))
}

/// The sound outputs whose sound can be heard now.
pub fn computer_sounds() -> Vec<Input> {
    #[cfg(target_os = "linux")]
    let devices = host().input_devices().map(|d| listed(d, is_monitor));
    #[cfg(not(target_os = "linux"))]
    let devices = host().output_devices().map(|d| listed(d, |_| true));
    devices.unwrap_or_default()
}

/// On the iPad the microphone gives nothing until the audio session is set to record, which cpal leaves to
/// the app. A replay sets it too, so its sound is heard with the Ring/Silent switch on silent. Playing stays possible, through the speaker rather than the earpiece, and Bluetooth headsets
/// can be the microphone.
///
/// The session mixes with others': listening must not silence the meeting app playing the other side, nor music
/// another app plays during a replay. The mode stays the default, not voice chat, whose echo cancelling would change
/// what the recognizer hears. A call's ring does not interrupt it (answering one does, see [`watch_session`]).
#[cfg(target_os = "ios")]
pub fn record_session() -> Result<()> {
    use objc2::runtime::NSObjectProtocol;
    use objc2_avf_audio::{AVAudioSession, AVAudioSessionCategoryOptions, AVAudioSessionCategoryPlayAndRecord};
    // SAFETY: the shared session is a process-wide singleton, and these are its documented setters.
    unsafe {
        let session = AVAudioSession::sharedInstance();
        let category = AVAudioSessionCategoryPlayAndRecord.context("no record category")?;
        let options = AVAudioSessionCategoryOptions::DefaultToSpeaker | AVAudioSessionCategoryOptions::AllowBluetoothHFP | AVAudioSessionCategoryOptions::MixWithOthers;
        session.setCategory_withOptions_error(category, options).map_err(|e| anyhow::anyhow!("the audio session refused to record: {e:?}"))?;
        // iPadOS 14.5 and later; asked rather than assumed, as a missing method would end the app.
        if session.respondsToSelector(objc2::sel!(setPrefersNoInterruptionsFromSystemAlerts:error:)) {
            if let Err(e) = session.setPrefersNoInterruptionsFromSystemAlerts_error(true) {
                eprintln!("audio session: alerts may interrupt listening: {e:?}");
            }
        }
        session.setActive_error(true).map_err(|e| anyhow::anyhow!("the audio session could not start: {e:?}"))?;
    }
    Ok(())
}

/// What the system did to the iPad's audio session, for the window to act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEvent {
    /// Listening was cut off: by another app taking the microphone (a call answered, Siri, an app whose session
    /// does not mix) when `by_app`, otherwise by the iPad itself, as when a cover closing turns the microphone off.
    Interrupted { by_app: bool },
    /// What cut it off is over. `resume` when the system says listening may carry on by itself.
    Ended { resume: bool },
}

/// Hear about interruptions to the iPad's audio session for as long as the app runs, on whatever thread the system
/// posts them. A route change (headphones or a Bluetooth headset coming or going) is handled by [`capture`] and only
/// logged here. Elsewhere there is no such session and nothing is heard.
#[cfg(target_os = "ios")]
pub fn watch_session(on: impl Fn(SessionEvent) + Send + Sync + 'static) {
    use block2::RcBlock;
    use objc2_avf_audio::{
        AVAudioSessionInterruptionNotification, AVAudioSessionInterruptionOptionKey, AVAudioSessionInterruptionOptions, AVAudioSessionInterruptionReasonKey,
        AVAudioSessionInterruptionType, AVAudioSessionInterruptionTypeKey, AVAudioSessionRouteChangeNotification, AVAudioSessionRouteChangeReasonKey,
    };
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSNumber, NSString};
    use std::ptr::NonNull;

    fn number(notification: &NSNotification, key: Option<&NSString>) -> Option<usize> {
        let value = notification.userInfo()?.objectForKey(key?)?;
        Some(value.downcast::<NSNumber>().ok()?.unsignedIntegerValue())
    }

    let center = NSNotificationCenter::defaultCenter();
    let interrupted = RcBlock::new(move |notification: NonNull<NSNotification>| {
        // SAFETY: the system passes a live notification for the duration of the call.
        let notification = unsafe { notification.as_ref() };
        // SAFETY: the keys are constant strings AVFAudio exports.
        let (kind, options, reason) = unsafe {
            (number(notification, AVAudioSessionInterruptionTypeKey), number(notification, AVAudioSessionInterruptionOptionKey), number(notification, AVAudioSessionInterruptionReasonKey))
        };
        let Some(kind) = kind else { return };
        let event = if AVAudioSessionInterruptionType(kind) == AVAudioSessionInterruptionType::Began {
            // 0 is another session; 2 the built-in microphone muted, 3 the device locked, 4 its route gone.
            SessionEvent::Interrupted { by_app: reason.unwrap_or(0) == 0 }
        } else {
            SessionEvent::Ended { resume: AVAudioSessionInterruptionOptions(options.unwrap_or(0)).contains(AVAudioSessionInterruptionOptions::ShouldResume) }
        };
        alcyo_diag::event("audio.session", serde_json::json!({ "event": format!("{event:?}"), "reason": reason }));
        on(event);
    });
    let routed = RcBlock::new(move |notification: NonNull<NSNotification>| {
        // SAFETY: as above.
        let reason = unsafe { number(notification.as_ref(), AVAudioSessionRouteChangeReasonKey) };
        alcyo_diag::event("audio.route", serde_json::json!({ "reason": reason }));
    });
    // SAFETY: the names are AVFAudio's constants, the blocks are Send + Sync in what they hold, and with no queue they
    // run on the posting thread. The observers stay for the life of the app, so their tokens are let go.
    unsafe {
        if let Some(name) = AVAudioSessionInterruptionNotification {
            std::mem::forget(center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &interrupted));
        }
        if let Some(name) = AVAudioSessionRouteChangeNotification {
            std::mem::forget(center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &routed));
        }
    }
}

#[cfg(not(target_os = "ios"))]
pub fn watch_session(_on: impl Fn(SessionEvent) + Send + Sync + 'static) {}

/// The chosen device, or the default when it is not there; true when it fell back.
fn microphone(host: &cpal::Host, chosen: Option<&str>) -> Result<(cpal::Device, bool)> {
    #[cfg(target_os = "ios")]
    record_session()?;
    let picked = chosen.and_then(|want| host.input_devices().ok()?.find(|d| id(d).as_deref() == Some(want)));
    let fell_back = chosen.is_some() && picked.is_none();
    let device = match picked {
        Some(device) => device,
        None => host.default_input_device().context("no microphone")?,
    };
    Ok((device, fell_back))
}

#[cfg(target_os = "linux")]
fn computer(host: &cpal::Host, chosen: Option<&str>) -> Result<(cpal::Device, bool)> {
    let monitors = || host.input_devices().into_iter().flatten().filter(|d| id(d).is_some_and(|i| is_monitor(&i)));
    let picked = chosen.and_then(|want| monitors().find(|d| id(d).as_deref() == Some(want)));
    let fell_back = chosen.is_some() && picked.is_none();
    if let Some(device) = picked {
        return Ok((device, fell_back));
    }
    // The default output's monitor is named after it; failing that, any output's.
    let default = host.default_output_device().and_then(|d| id(&d)).map(|sink| format!("{sink}.monitor"));
    let device = monitors().find(|d| id(d) == default).or_else(|| monitors().next()).context("no sound output to listen to")?;
    Ok((device, fell_back))
}

#[cfg(not(target_os = "linux"))]
#[cfg_attr(target_os = "ios", allow(dead_code))]
fn computer(host: &cpal::Host, chosen: Option<&str>) -> Result<(cpal::Device, bool)> {
    let picked = chosen.and_then(|want| host.output_devices().ok()?.find(|d| id(d).as_deref() == Some(want)));
    let fell_back = chosen.is_some() && picked.is_none();
    let device = match picked {
        Some(device) => device,
        None => host.default_output_device().context("no sound output to listen to")?,
    };
    Ok((device, fell_back))
}

/// Start hearing `device`, handing each piece to `push` as 16 kHz mono. An output is heard through its
/// loopback, which cpal opens as an input in the output's own format.
fn open(device: &cpal::Device, loopback: bool, broken: &Arc<AtomicBool>, push: impl FnMut(Vec<f32>) + Send + 'static) -> Result<cpal::Stream> {
    let supported = if loopback && cfg!(not(target_os = "linux")) { device.default_output_config()? } else { device.default_input_config()? };
    let channels = supported.channels() as usize;
    let ratio = f64::from(supported.sample_rate()) / f64::from(SAMPLE_RATE);
    let mut config = supported.config();
    if let cpal::SupportedBufferSize::Range { min, max } = *supported.buffer_size() {
        config.buffer_size = cpal::BufferSize::Fixed((supported.sample_rate() / 50).clamp(min, max));
    }
    let resample = Resample { ratio, position: 0.0, push };
    let broken = broken.clone();
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => build::<f32>(device, config, channels, resample, broken)?,
        cpal::SampleFormat::I16 => build::<i16>(device, config, channels, resample, broken)?,
        cpal::SampleFormat::I32 => build::<i32>(device, config, channels, resample, broken)?,
        cpal::SampleFormat::U16 => build::<u16>(device, config, channels, resample, broken)?,
        cpal::SampleFormat::U8 => build::<u8>(device, config, channels, resample, broken)?,
        other => return Err(anyhow!("unsupported sample format {other:?}")),
    };
    stream.play()?;
    Ok(stream)
}

struct Resample<P> {
    ratio: f64,
    position: f64,
    push: P,
}

impl<P: FnMut(Vec<f32>)> Resample<P> {
    fn send(&mut self, mono: Vec<f32>) {
        let mut out = Vec::with_capacity((mono.len() as f64 / self.ratio) as usize + 1);
        while (self.position as usize) < mono.len() {
            out.push(mono[self.position as usize]);
            self.position += self.ratio;
        }
        self.position -= mono.len() as f64;
        (self.push)(out);
    }
}

fn build<T>(device: &cpal::Device, config: cpal::StreamConfig, channels: usize, mut resample: Resample<impl FnMut(Vec<f32>) + Send + 'static>, broken: Arc<AtomicBool>) -> Result<cpal::Stream>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let stream = device.build_input_stream::<T, _, _>(
        config,
        move |data: &[T], _| resample.send(data.chunks(channels).map(|f| f.iter().map(|&s| s.to_sample::<f32>()).sum::<f32>() / channels as f32).collect()),
        move |e: cpal::Error| {
            eprintln!("listening: {e}");
            if needs_reopening(e.kind()) {
                broken.store(true, Ordering::Relaxed);
            }
        },
        None,
    )?;
    Ok(stream)
}

/// Mix what the computer played into a piece from the microphone, taking as much of it as the piece is
/// long; when the computer has played less, the rest is the microphone alone.
fn mix(piece: &mut [f32], computer: &mut VecDeque<f32>) {
    let n = piece.len().min(computer.len());
    for (s, c) in piece.iter_mut().zip(computer.drain(..n)) {
        *s = (*s + c).clamp(-1.0, 1.0);
    }
}

/// Hold the computer's sound for the microphone, keeping no more than [`MAX_LAG`] of it.
fn hold(computer: &mut VecDeque<f32>, piece: Vec<f32>) {
    computer.extend(piece);
    let over = computer.len().saturating_sub(MAX_LAG);
    computer.drain(..over);
}

/// A stream that reported this has to be opened again to be heard: the route it was on changed under it (iPad
/// headphones or a Bluetooth headset coming or going, the session's category or route overridden) or its device went.
/// One that only followed the route (`DeviceChanged`) goes on as it is.
fn needs_reopening(kind: cpal::ErrorKind) -> bool {
    matches!(kind, cpal::ErrorKind::StreamInvalidated | cpal::ErrorKind::DeviceNotAvailable)
}

/// Streams that broke are opened again on the iPad, whose routes change under a meeting; the most tries in a row
/// before giving up, half a second apart.
const REOPEN_TRIES: u32 = 6;

/// Open what `sources` asks for, sending what is heard to `samples`; a stream that breaks sets `broken`. With both,
/// the computer's sound is `held` for the microphone to mix in. The iPad's own sound is not a stream of these: it
/// is heard apart (sck.rs, from [`capture`]), into `held` or straight to `samples`, as a route change that opens these
/// again must not ask the person what to share again.
fn open_sources(host: &cpal::Host, samples: &Sender<Vec<f32>>, sources: &Sources, held: &Arc<Mutex<VecDeque<f32>>>, broken: &Arc<AtomicBool>, warn: &impl Fn(Warning)) -> Result<Vec<cpal::Stream>> {
    let tx = samples.clone();
    let mut streams = vec![];
    match sources.listen {
        Listen::Microphone => {
            let (device, fell_back) = microphone(host, sources.microphone.as_deref())?;
            if fell_back {
                warn(Warning::MicrophoneGone);
            }
            streams.push(open(&device, false, broken, move |piece| drop(tx.send(piece)))?);
        }
        #[cfg(target_os = "ios")]
        Listen::Computer => {}
        #[cfg(not(target_os = "ios"))]
        Listen::Computer => {
            let (device, fell_back) = computer(host, sources.computer.as_deref())?;
            if fell_back {
                warn(Warning::ComputerGone);
            }
            streams.push(open(&device, true, broken, move |piece| drop(tx.send(piece))).context("hearing the computer's sound")?);
        }
        Listen::Both => {
            // The microphone keeps time: each of its pieces takes with it what the computer played meanwhile.
            // The computer is silent between sounds on some systems, and the room never is.
            let held = held.clone();
            #[cfg(not(target_os = "ios"))]
            {
                let opened = computer(host, sources.computer.as_deref()).and_then(|(device, fell_back)| {
                    let held = held.clone();
                    let stream = open(&device, true, broken, move |piece| hold(&mut held.lock().unwrap_or_else(|e| e.into_inner()), piece))?;
                    Ok((stream, fell_back))
                });
                match opened {
                    Ok((stream, fell_back)) => {
                        if fell_back {
                            warn(Warning::ComputerGone);
                        }
                        streams.push(stream);
                    }
                    Err(e) => warn(Warning::ComputerFailed(format!("{e:#}"))),
                }
            }
            let (device, fell_back) = microphone(host, sources.microphone.as_deref())?;
            if fell_back {
                warn(Warning::MicrophoneGone);
            }
            streams.push(open(&device, false, broken, move |mut piece| {
                mix(&mut piece, &mut held.lock().unwrap_or_else(|e| e.into_inner()));
                let _ = tx.send(piece);
            })?);
        }
    }
    Ok(streams)
}

/// On the iPad, the shortest time between two openings of the streams: opening them sets the session's category,
/// which can itself report a change, and that must not become a loop.
const REOPEN_GAP: Duration = Duration::from_secs(1);

/// Open the streams, trying again on the iPad: the microphone a moment ago held by listening that was paused, or by
/// a call just over, can take a moment to be given back.
fn open_retrying(host: &cpal::Host, samples: &Sender<Vec<f32>>, sources: &Sources, held: &Arc<Mutex<VecDeque<f32>>>, broken: &Arc<AtomicBool>, warn: &impl Fn(Warning), stop: &AtomicBool) -> Result<Vec<cpal::Stream>> {
    let tries = if cfg!(target_os = "ios") { REOPEN_TRIES } else { 1 };
    let mut tried = 0;
    loop {
        match open_sources(host, samples, sources, held, broken, warn) {
            Ok(streams) => return Ok(streams),
            Err(e) if tried + 1 >= tries || stop.load(Ordering::Relaxed) => return Err(e),
            Err(e) => {
                eprintln!("listening, trying again: {e:#}");
                tried += 1;
                thread::sleep(Duration::from_millis(500));
            }
        }
    }
}

/// Live capture, mono at 16 kHz, until `stop` is set. A chosen device that is gone is replaced by the
/// default, and `warn` hears about it; so does the computer's sound failing while the microphone goes on.
/// On the iPad a stream whose route changed under it is opened again, into the same stream of samples, so the
/// meeting goes on as if nothing happened. The iPad's own sound is asked for once, at the start: when it cannot be
/// had, or the person stops sharing it, the microphone listens in its place.
pub fn capture(stop: &AtomicBool, samples: &Sender<Vec<f32>>, sources: &Sources, warn: impl Fn(Warning)) -> Result<()> {
    let host = host();
    let broken = Arc::new(AtomicBool::new(false));
    let held = Arc::new(Mutex::new(VecDeque::<f32>::with_capacity(MAX_LAG)));
    #[allow(unused_mut)]
    let mut sources = sources.clone();
    #[cfg(target_os = "ios")]
    let hush = Arc::new(Mutex::new(crate::device_sound::Hush::new(std::time::Instant::now())));
    #[cfg(target_os = "ios")]
    let mut device = None;
    #[cfg(target_os = "ios")]
    if sources.listen.computer() {
        record_session()?;
        let (to, into, heard, alone) = (samples.clone(), held.clone(), hush.clone(), sources.listen == Listen::Computer);
        match crate::sck::start(stop, move |piece| {
            heard.lock().unwrap_or_else(|e| e.into_inner()).hear(&piece);
            if alone {
                let _ = to.send(piece);
            } else {
                hold(&mut into.lock().unwrap_or_else(|e| e.into_inner()), piece);
            }
        }) {
            Ok(capture) => device = Some(capture),
            // Cancelled in the picker, or refused: the microphone listens alone, and the person is told.
            Err(e) => {
                warn(Warning::ComputerFailed(format!("{e:#}")));
                sources.listen = Listen::Microphone;
            }
        }
    }
    let mut streams = open_retrying(&host, samples, &sources, &held, &broken, &warn, stop)?;
    let mut opened = std::time::Instant::now();
    while !stop.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(50));
        #[cfg(target_os = "ios")]
        if let Some(shared) = &device {
            if hush.lock().unwrap_or_else(|e| e.into_inner()).tell(std::time::Instant::now()) {
                warn(Warning::DeviceSilent);
            }
            if shared.stopped() {
                device = None;
                warn(Warning::DeviceStopped);
                // With both, the microphone goes on as it is; alone, it takes the iPad's sound's place.
                let alone = sources.listen == Listen::Computer;
                sources.listen = Listen::Microphone;
                if alone {
                    drop(std::mem::take(&mut streams));
                    streams = open_retrying(&host, samples, &sources, &held, &broken, &warn, stop)?;
                    opened = std::time::Instant::now();
                }
            }
        }
        // A break is left set until it is acted on, so one reported just after opening is not lost.
        if !cfg!(target_os = "ios") || !broken.load(Ordering::Relaxed) || opened.elapsed() < REOPEN_GAP {
            continue;
        }
        broken.store(false, Ordering::Relaxed);
        // The old streams go first: the iPad has one microphone, and one session.
        drop(std::mem::take(&mut streams));
        alcyo_diag::event("audio.reopen", serde_json::json!({}));
        streams = open_retrying(&host, samples, &sources, &held, &broken, &warn, stop).context("listening again after the sound's route changed")?;
        opened = std::time::Instant::now();
    }
    #[cfg(target_os = "ios")]
    drop(device);
    drop(streams);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_names_where_to_listen() {
        for listen in [Listen::Microphone, Listen::Computer, Listen::Both] {
            // A computer hears all three; an iPad before iPadOS 27 only the microphone.
            let expected = if listen.usable() { listen } else { Listen::Microphone };
            assert_eq!(Listen::from_setting(listen.setting()), expected);
        }
        assert!(Listen::Microphone.usable());
        assert_eq!(Listen::available().len(), 3, "the iPad shows all three, its own sound greyed until iPadOS 27");
        assert_eq!(Listen::from_setting(""), Listen::Microphone);
        assert!(Listen::Both.microphone() && Listen::Both.computer());
        assert!(!Listen::Computer.microphone() && !Listen::Microphone.computer());
    }

    #[test]
    fn the_computer_is_mixed_in_and_never_falls_far_behind() {
        let mut held = VecDeque::new();
        hold(&mut held, vec![0.25; 3]);
        let mut piece = vec![0.5; 5];
        mix(&mut piece, &mut held);
        // What the computer played is added where there is some, and the rest is the microphone alone.
        assert_eq!(piece, [0.75, 0.75, 0.75, 0.5, 0.5]);
        assert!(held.is_empty());
        // Loud on both is kept within range.
        hold(&mut held, vec![0.8; 2]);
        let mut loud = vec![0.6, -0.9];
        mix(&mut loud, &mut held);
        assert_eq!(loud[0], 1.0);
        assert!((loud[1] + 0.1).abs() < 1e-6);
        // A computer that runs ahead loses its oldest sound, not its newest.
        hold(&mut held, vec![0.1; MAX_LAG]);
        hold(&mut held, vec![0.2; 10]);
        assert_eq!(held.len(), MAX_LAG);
        assert_eq!(held.back(), Some(&0.2));
    }

    #[test]
    fn only_a_stream_that_lost_its_route_is_opened_again() {
        assert!(needs_reopening(cpal::ErrorKind::StreamInvalidated));
        assert!(needs_reopening(cpal::ErrorKind::DeviceNotAvailable));
        // Following the route needs nothing, and a glitch is only a glitch.
        assert!(!needs_reopening(cpal::ErrorKind::DeviceChanged));
        assert!(!needs_reopening(cpal::ErrorKind::Xrun));
    }

    #[test]
    fn a_monitor_is_not_a_microphone() {
        assert!(is_monitor("alsa_output.pci-0000_00_1f.3.analog-stereo.monitor"));
        assert!(!is_monitor("alsa_input.pci-0000_00_1f.3.analog-stereo"));
    }
}
