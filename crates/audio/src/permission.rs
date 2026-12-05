//! Asking for what listening needs (the microphone, Apple's speech recognition, the computer's sound) every time
//! listening starts, not only the first time.
//!
//! The system's own prompt can only be shown while the answer is still open: once someone has said no, iPadOS and
//! macOS answer every later request "denied" at once, without a prompt, and only the Settings app can change it
//! ([`AVAudioApplication.requestRecordPermission`], [`AVCaptureDevice.requestAccess(for:)`],
//! [`SFSpeechRecognizer.requestAuthorization`]). So when the answer is open the system asks ([`Step::Ask`]), and when
//! it is no, Alcyo says so itself and offers the settings page where it is turned on ([`Step::Explain`]), each time.
//! When the app comes back to the front with it turned on, listening starts by itself, once ([`Gate::returned`]).
//!
//! [`AVAudioApplication.requestRecordPermission`]: https://developer.apple.com/documentation/avfaudio/avaudioapplication/requestrecordpermission(completionhandler:)
//! [`AVCaptureDevice.requestAccess(for:)`]: https://developer.apple.com/documentation/avfoundation/avcapturedevice/requestaccess(for:completionhandler:)
//! [`SFSpeechRecognizer.requestAuthorization`]: https://developer.apple.com/documentation/speech/sfspeechrecognizer/requestauthorization(_:)

use std::fmt;

/// Something listening needs the system's permission for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Need {
    Microphone,
    /// Apple's speech recognition, when it is what hears.
    Speech,
    /// The sound the device plays: a CoreAudio tap on a Mac, ScreenCaptureKit on an iPad (iPadOS 27).
    ComputerSound,
}

/// How a permission stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Never asked: the system's prompt can still be shown.
    Undetermined,
    /// Said no, or not allowed on this device: only Settings can change it.
    Denied,
    Granted,
    /// This platform cannot tell before trying, as for the computer's sound on a Mac, or anything on Linux.
    Unknown,
}

/// Where permissions are read and asked for: the system's, or a stand-in in tests.
pub trait Permissions {
    fn access(&self, need: Need) -> Access;
    /// Show the system's prompt; `answered` hears whether it was allowed, on any thread.
    fn request(&self, need: Need, answered: Box<dyn FnOnce(bool) + Send>);
}

/// What to do about a press of Start listening, or the app coming back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Everything needed is allowed, as far as can be told: listen.
    Listen,
    /// Show the system's prompt for this, and come back with [`Gate::answered`].
    Ask(Need),
    /// It is turned off: say so, with a way to the settings where it is turned on.
    Explain(Need),
    /// Nothing to do.
    Nothing,
}

/// Turns a press of Start listening into what to do, remembering a press that was refused so the return from
/// Settings can listen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gate {
    /// Listening was asked for and refused, and has not been given up on.
    tried: bool,
    /// The settings page was opened from the explanation.
    opened: bool,
    /// The refusal was found by trying, for something that cannot be read beforehand.
    by_trying: bool,
}

impl Gate {
    /// As it was before the app was ended: iPadOS ends an app whose privacy settings change, so a return from Settings
    /// can be a fresh launch.
    pub fn resumed(opened_settings: bool) -> Self {
        Self { tried: opened_settings, opened: opened_settings, by_trying: false }
    }

    /// Whether a return to the app should still listen.
    pub fn waiting(&self) -> bool {
        self.tried
    }

    /// Whether the settings page was opened for a press that is still waiting.
    pub fn opened_settings(&self) -> bool {
        self.tried && self.opened
    }

    fn first_missing(permissions: &dyn Permissions, needs: &[Need]) -> Option<(Need, Access)> {
        needs.iter().map(|&need| (need, permissions.access(need))).find(|(_, access)| matches!(access, Access::Undetermined | Access::Denied))
    }

    /// Start listening was pressed, for listening that needs `needs`.
    pub fn start(&mut self, permissions: &dyn Permissions, needs: &[Need]) -> Step {
        self.opened = false;
        self.by_trying = false;
        match Self::first_missing(permissions, needs) {
            None => {
                self.tried = false;
                Step::Listen
            }
            Some((need, Access::Undetermined)) => {
                self.tried = true;
                Step::Ask(need)
            }
            Some((need, _)) => {
                self.tried = true;
                Step::Explain(need)
            }
        }
    }

    /// The system's prompt was answered. Allowed, the next thing needed is looked at, or listening starts; refused,
    /// that was the answer to this press, and nothing more is said until the next.
    pub fn answered(&mut self, permissions: &dyn Permissions, needs: &[Need], allowed: bool) -> Step {
        if !self.tried {
            return Step::Nothing;
        }
        if !allowed {
            *self = Self::default();
            return Step::Nothing;
        }
        self.start(permissions, needs)
    }

    /// Listening failed for want of `need`, which could not be told before trying (Windows' privacy switch, a Linux
    /// portal, a Mac's computer sound): explained as a refusal is.
    pub fn refused(&mut self, need: Need) -> Step {
        self.tried = true;
        self.opened = false;
        self.by_trying = true;
        Step::Explain(need)
    }

    /// The settings page was opened from the explanation.
    pub fn open_settings(&mut self) {
        if self.tried {
            self.opened = true;
        }
    }

    /// The explanation was put away without going to Settings: the press is given up on.
    pub fn cancel(&mut self) {
        *self = Self::default();
    }

    /// The app came back to the front. When a refused press is waiting and everything is allowed now, listening
    /// starts, once. When the refusal was found by trying, what cannot be read beforehand counts as allowed only after
    /// Settings was opened, so coming back from anywhere else does not try again and again.
    pub fn returned(&mut self, permissions: &dyn Permissions, needs: &[Need]) -> Step {
        if !self.tried {
            return Step::Nothing;
        }
        let accesses: Vec<Access> = needs.iter().map(|&need| permissions.access(need)).collect();
        if accesses.iter().any(|a| matches!(a, Access::Undetermined | Access::Denied)) {
            return Step::Nothing;
        }
        if accesses.contains(&Access::Unknown) && self.by_trying && !self.opened {
            return Step::Nothing;
        }
        *self = Self::default();
        Step::Listen
    }
}

/// An error saying listening could not start because `0` is not allowed; [`blocked`] finds it in an error's chain.
/// What hears the device's sound on the iPad can return it too, to have it explained like the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blocked(pub Need);

impl fmt::Display for Blocked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Need::Microphone => f.write_str("microphone access is off for Alcyo"),
            Need::Speech => f.write_str("speech recognition is off for Alcyo"),
            Need::ComputerSound => f.write_str("recording the device's sound is off for Alcyo"),
        }
    }
}

impl std::error::Error for Blocked {}

/// What permission, if any, an error from listening says was missing.
pub fn blocked(error: &anyhow::Error) -> Option<Need> {
    // anyhow finds a context anywhere in the chain, which a plain walk over sources would not.
    error.downcast_ref::<Blocked>().map(|b| b.0)
}

/// Whether a device failed to open because the system would not let this app use it: cpal's PermissionDenied, or on
/// Windows E_ACCESSDENIED, which cpal passes on unclassified.
pub(crate) fn refused_by_system(error: &anyhow::Error) -> bool {
    if error.downcast_ref::<cpal::Error>().is_some_and(|e| e.kind() == cpal::ErrorKind::PermissionDenied) {
        return true;
    }
    error.chain().any(|e| {
        if let Some(e) = e.downcast_ref::<cpal::Error>() {
            if e.kind() == cpal::ErrorKind::PermissionDenied {
                return true;
            }
        }
        // E_ACCESSDENIED, 0x80070005, as io::Error writes a Windows HRESULT.
        cfg!(windows) && e.to_string().contains("-2147024891")
    })
}

/// The page where `need` is turned on, for the system to open: on the iPad the app's own page in Settings
/// ([`UIApplication.openSettingsURLString`], whose value this is), with its Microphone and Speech Recognition
/// switches; on a Mac the pane in Privacy & Security; on Windows the microphone's privacy page. Linux has no
/// standard one.
///
/// [`UIApplication.openSettingsURLString`]: https://developer.apple.com/documentation/uikit/uiapplication/opensettingsurlstring
pub fn settings_url(need: Need) -> Option<&'static str> {
    if cfg!(target_os = "ios") {
        return Some("app-settings:");
    }
    if cfg!(target_os = "macos") {
        return Some(match need {
            Need::Microphone => "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
            Need::Speech => "x-apple.systempreferences:com.apple.preference.security?Privacy_SpeechRecognition",
            // Screen & System Audio Recording, where the system-audio-only permission is listed too.
            Need::ComputerSound => "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
        });
    }
    if cfg!(windows) && need == Need::Microphone {
        // https://learn.microsoft.com/en-us/windows/apps/develop/launch/launch-settings-app
        return Some("ms-settings:privacy-microphone");
    }
    None
}

/// The system's permissions on this device.
pub struct System;

impl Permissions for System {
    fn access(&self, need: Need) -> Access {
        platform::access(need)
    }

    fn request(&self, need: Need, answered: Box<dyn FnOnce(bool) + Send>) {
        platform::request(need, answered)
    }
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
mod platform {
    //! AVFoundation and Speech, through the Objective-C runtime.
    use super::{Access, Need};
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::msg_send;
    #[cfg(target_os = "ios")]
    use objc2::sel;
    use std::ffi::CStr;
    use std::sync::Mutex;

    #[cfg(target_os = "macos")]
    #[link(name = "AVFoundation", kind = "framework")]
    extern "C" {
        static AVMediaTypeAudio: *const AnyObject;
    }
    #[cfg(target_os = "macos")]
    #[link(name = "Speech", kind = "framework")]
    extern "C" {}

    /// Whether the app's Info.plist says why it wants `key`: without it the system ends the app on asking, as with a
    /// program run straight from the build rather than from its package.
    fn described(key: &CStr) -> bool {
        let (Some(bundle), Some(string)) = (AnyClass::get(c"NSBundle"), AnyClass::get(c"NSString")) else { return false };
        // SAFETY: NSBundle's main bundle and NSString's UTF-8 constructor, with a NUL-ended string that outlives the
        // call; objectForInfoDictionaryKey: takes any object and returns one or nil.
        unsafe {
            let main: *mut AnyObject = msg_send![bundle, mainBundle];
            let key: *mut AnyObject = msg_send![string, stringWithUTF8String: key.as_ptr()];
            if main.is_null() || key.is_null() {
                return false;
            }
            let value: *mut AnyObject = msg_send![main, objectForInfoDictionaryKey: key];
            !value.is_null()
        }
    }

    fn usage_key(need: Need) -> Option<&'static CStr> {
        match need {
            Need::Microphone => Some(c"NSMicrophoneUsageDescription"),
            Need::Speech => Some(c"NSSpeechRecognitionUsageDescription"),
            Need::ComputerSound => None,
        }
    }

    /// SFSpeechRecognizer's and AVCaptureDevice's statuses: notDetermined 0, restricted (1 for capture, 2 for speech),
    /// denied, authorized 3.
    fn from_status(status: isize, denied: &[isize]) -> Access {
        match status {
            0 => Access::Undetermined,
            3 => Access::Granted,
            s if denied.contains(&s) => Access::Denied,
            _ => Access::Unknown,
        }
    }

    pub fn access(need: Need) -> Access {
        let Some(key) = usage_key(need) else { return Access::Unknown };
        if !described(key) {
            return Access::Unknown;
        }
        match need {
            Need::Microphone => microphone(),
            Need::Speech => {
                let Some(class) = AnyClass::get(c"SFSpeechRecognizer") else { return Access::Unknown };
                // SAFETY: a class method taking nothing and returning SFSpeechRecognizerAuthorizationStatus, an NSInteger.
                let status: isize = unsafe { msg_send![class, authorizationStatus] };
                from_status(status, &[1, 2])
            }
            Need::ComputerSound => Access::Unknown,
        }
    }

    #[cfg(target_os = "ios")]
    fn microphone() -> Access {
        // AVAudioApplication (iPadOS 17) or, before it, AVAudioSession: the same four-letter codes.
        const UNDETERMINED: u32 = u32::from_be_bytes(*b"undt");
        const DENIED: u32 = u32::from_be_bytes(*b"deny");
        const GRANTED: u32 = u32::from_be_bytes(*b"grnt");
        // SAFETY: shared instances of both, and their recordPermission: an NSInteger enum on AVAudioApplication, an
        // NSUInteger one on AVAudioSession.
        let status: u32 = unsafe {
            if let Some(class) = AnyClass::get(c"AVAudioApplication").filter(|c| c.metaclass().responds_to(sel!(sharedInstance))) {
                let shared: *mut AnyObject = msg_send![class, sharedInstance];
                if shared.is_null() {
                    return Access::Unknown;
                }
                let status: isize = msg_send![shared, recordPermission];
                status as u32
            } else if let Some(class) = AnyClass::get(c"AVAudioSession") {
                let shared: *mut AnyObject = msg_send![class, sharedInstance];
                if shared.is_null() {
                    return Access::Unknown;
                }
                let status: usize = msg_send![shared, recordPermission];
                status as u32
            } else {
                return Access::Unknown;
            }
        };
        match status {
            UNDETERMINED => Access::Undetermined,
            DENIED => Access::Denied,
            GRANTED => Access::Granted,
            _ => Access::Unknown,
        }
    }

    #[cfg(target_os = "macos")]
    fn microphone() -> Access {
        let Some(class) = AnyClass::get(c"AVCaptureDevice") else { return Access::Unknown };
        // SAFETY: AVMediaTypeAudio is AVFoundation's constant NSString, and authorizationStatusForMediaType: returns
        // AVAuthorizationStatus, an NSInteger.
        let status: isize = unsafe {
            if AVMediaTypeAudio.is_null() {
                return Access::Unknown;
            }
            msg_send![class, authorizationStatusForMediaType: AVMediaTypeAudio]
        };
        from_status(status, &[1, 2])
    }

    /// The answer, given once whichever way it comes.
    fn once(answered: Box<dyn FnOnce(bool) + Send>) -> impl Fn(bool) {
        let answered = Mutex::new(Some(answered));
        move |granted| {
            if let Some(answer) = answered.lock().unwrap_or_else(|e| e.into_inner()).take() {
                answer(granted);
            }
        }
    }

    pub fn request(need: Need, answered: Box<dyn FnOnce(bool) + Send>) {
        if usage_key(need).is_none_or(|key| !described(key)) {
            answered(true);
            return;
        }
        let answer = once(answered);
        match need {
            Need::Microphone => {
                let reply = block2::RcBlock::new(move |granted: Bool| answer(granted.as_bool()));
                // SAFETY: each method calls the block once with the answer, on a thread of its own, and copies it.
                unsafe {
                    #[cfg(target_os = "ios")]
                    {
                        if let Some(class) = AnyClass::get(c"AVAudioApplication").filter(|c| c.metaclass().responds_to(sel!(requestRecordPermissionWithCompletionHandler:))) {
                            let _: () = msg_send![class, requestRecordPermissionWithCompletionHandler: &*reply];
                        } else if let Some(class) = AnyClass::get(c"AVAudioSession") {
                            let session: *mut AnyObject = msg_send![class, sharedInstance];
                            if !session.is_null() {
                                let _: () = msg_send![session, requestRecordPermission: &*reply];
                            }
                        }
                    }
                    #[cfg(target_os = "macos")]
                    if let Some(class) = AnyClass::get(c"AVCaptureDevice").filter(|_| !AVMediaTypeAudio.is_null()) {
                        let _: () = msg_send![class, requestAccessForMediaType: AVMediaTypeAudio, completionHandler: &*reply];
                    }
                }
            }
            Need::Speech => {
                let Some(class) = AnyClass::get(c"SFSpeechRecognizer") else {
                    answer(false);
                    return;
                };
                let reply = block2::RcBlock::new(move |status: isize| answer(status == 3));
                // SAFETY: requestAuthorization: calls the block once with the status, on a thread of its own.
                unsafe {
                    let _: () = msg_send![class, requestAuthorization: &*reply];
                }
            }
            Need::ComputerSound => answer(true),
        }
    }
}

#[cfg(windows)]
mod platform {
    //! Windows does not tell a desktop app whether it may use the microphone, but its privacy switches are kept in the
    //! registry: the device's, the user's, and "Let desktop apps access your microphone". Any of them off is a no;
    //! otherwise it can only be told by trying.
    use super::{Access, Need};
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};

    const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn denied(root: HKEY, key: &str) -> bool {
        let (key, name) = (wide(key), wide("Value"));
        let mut buffer = [0_u16; 16];
        let mut size = std::mem::size_of_val(&buffer) as u32;
        // SAFETY: NUL-ended names, and a buffer whose size in bytes is passed with it.
        let status = unsafe { RegGetValueW(root, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut size) };
        if status != 0 {
            return false;
        }
        let text = String::from_utf16_lossy(&buffer[..(size as usize / 2).min(buffer.len())]);
        text.trim_end_matches('\0').eq_ignore_ascii_case("Deny")
    }

    pub fn access(need: Need) -> Access {
        if need != Need::Microphone {
            return Access::Unknown;
        }
        let nonpackaged = format!(r"{STORE}\NonPackaged");
        if denied(HKEY_LOCAL_MACHINE, STORE) || denied(HKEY_CURRENT_USER, STORE) || denied(HKEY_CURRENT_USER, &nonpackaged) {
            Access::Denied
        } else {
            Access::Unknown
        }
    }

    pub fn request(_: Need, answered: Box<dyn FnOnce(bool) + Send>) {
        answered(true);
    }
}

#[cfg(not(any(target_os = "ios", target_os = "macos", windows)))]
mod platform {
    //! Linux asks nothing of an app before it opens a device; a portal refusing a sandboxed one shows as the device
    //! failing to open.
    use super::{Access, Need};

    pub fn access(_: Need) -> Access {
        Access::Unknown
    }

    pub fn request(_: Need, answered: Box<dyn FnOnce(bool) + Send>) {
        answered(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    /// Permissions as a test sets them, counting the prompts shown.
    #[derive(Default)]
    struct Mock {
        access: RefCell<HashMap<Need, Access>>,
        prompts: RefCell<Vec<Need>>,
    }

    impl Mock {
        fn with(pairs: &[(Need, Access)]) -> Self {
            let mock = Self::default();
            for &(need, access) in pairs {
                mock.set(need, access);
            }
            mock
        }

        fn set(&self, need: Need, access: Access) {
            self.access.borrow_mut().insert(need, access);
        }
    }

    impl Permissions for Mock {
        fn access(&self, need: Need) -> Access {
            *self.access.borrow().get(&need).unwrap_or(&Access::Granted)
        }

        fn request(&self, need: Need, answered: Box<dyn FnOnce(bool) + Send>) {
            self.prompts.borrow_mut().push(need);
            answered(false);
        }
    }

    const MIC: &[Need] = &[Need::Microphone];

    #[test]
    fn never_asked_shows_the_systems_prompt() {
        let mock = Mock::with(&[(Need::Microphone, Access::Undetermined)]);
        let mut gate = Gate::default();
        assert_eq!(gate.start(&mock, MIC), Step::Ask(Need::Microphone));
        // Allowed: listening starts at once.
        mock.set(Need::Microphone, Access::Granted);
        assert_eq!(gate.answered(&mock, MIC, true), Step::Listen);
        assert!(!gate.waiting());
    }

    #[test]
    fn a_no_to_the_prompt_is_that_presss_answer() {
        let mock = Mock::with(&[(Need::Microphone, Access::Undetermined)]);
        let mut gate = Gate::default();
        assert_eq!(gate.start(&mock, MIC), Step::Ask(Need::Microphone));
        mock.set(Need::Microphone, Access::Denied);
        assert_eq!(gate.answered(&mock, MIC, false), Step::Nothing);
        assert_eq!(gate.returned(&mock, MIC), Step::Nothing);
        // The next press explains, as the system will not ask again.
        assert_eq!(gate.start(&mock, MIC), Step::Explain(Need::Microphone));
    }

    #[test]
    fn denied_is_explained_on_every_press() {
        let mock = Mock::with(&[(Need::Microphone, Access::Denied)]);
        let mut gate = Gate::default();
        for _ in 0..3 {
            assert_eq!(gate.start(&mock, MIC), Step::Explain(Need::Microphone));
            gate.cancel();
            assert_eq!(gate.returned(&mock, MIC), Step::Nothing, "cancelled, a return does not listen");
        }
        assert!(mock.prompts.borrow().is_empty(), "the system is never asked once it has said no");
    }

    #[test]
    fn turned_on_in_settings_listens_on_return_once() {
        let mock = Mock::with(&[(Need::Microphone, Access::Denied)]);
        let mut gate = Gate::default();
        assert_eq!(gate.start(&mock, MIC), Step::Explain(Need::Microphone));
        gate.open_settings();
        // Back without turning it on: nothing, and still waiting.
        assert_eq!(gate.returned(&mock, MIC), Step::Nothing);
        assert!(gate.waiting());
        mock.set(Need::Microphone, Access::Granted);
        assert_eq!(gate.returned(&mock, MIC), Step::Listen);
        // Only once: coming back again later does not start listening again.
        assert_eq!(gate.returned(&mock, MIC), Step::Nothing);
    }

    #[test]
    fn granted_listens_and_a_return_without_a_press_does_nothing() {
        let mock = Mock::default();
        let mut gate = Gate::default();
        assert_eq!(gate.returned(&mock, MIC), Step::Nothing);
        assert_eq!(gate.start(&mock, MIC), Step::Listen);
        assert_eq!(gate.returned(&mock, MIC), Step::Nothing);
    }

    #[test]
    fn each_need_is_looked_at_in_turn() {
        let needs = &[Need::Microphone, Need::Speech];
        let mock = Mock::with(&[(Need::Microphone, Access::Undetermined), (Need::Speech, Access::Undetermined)]);
        let mut gate = Gate::default();
        assert_eq!(gate.start(&mock, needs), Step::Ask(Need::Microphone));
        mock.set(Need::Microphone, Access::Granted);
        assert_eq!(gate.answered(&mock, needs, true), Step::Ask(Need::Speech));
        mock.set(Need::Speech, Access::Granted);
        assert_eq!(gate.answered(&mock, needs, true), Step::Listen);
        // Speech turned off later is explained, the microphone being fine.
        mock.set(Need::Speech, Access::Denied);
        assert_eq!(gate.start(&mock, needs), Step::Explain(Need::Speech));
    }

    #[test]
    fn what_cannot_be_told_listens_on_return_only_after_settings() {
        // Windows or Linux: nothing to read; listening failed for want of the microphone.
        let mock = Mock::with(&[(Need::Microphone, Access::Unknown)]);
        let mut gate = Gate::default();
        assert_eq!(gate.start(&mock, MIC), Step::Listen);
        assert_eq!(gate.refused(Need::Microphone), Step::Explain(Need::Microphone));
        assert_eq!(gate.returned(&mock, MIC), Step::Nothing, "back from elsewhere: not tried again and again");
        gate.open_settings();
        assert_eq!(gate.returned(&mock, MIC), Step::Listen);
        assert_eq!(gate.returned(&mock, MIC), Step::Nothing);
    }

    #[test]
    fn what_cannot_be_told_does_not_hold_back_a_refusal_that_could() {
        // A Mac listening to both: the microphone was off, the computer's sound cannot be read beforehand.
        let needs = &[Need::Microphone, Need::ComputerSound];
        let mock = Mock::with(&[(Need::Microphone, Access::Denied), (Need::ComputerSound, Access::Unknown)]);
        let mut gate = Gate::default();
        assert_eq!(gate.start(&mock, needs), Step::Explain(Need::Microphone));
        mock.set(Need::Microphone, Access::Granted);
        assert_eq!(gate.returned(&mock, needs), Step::Listen, "turned on by way of System Settings opened by hand");
    }

    #[test]
    fn a_return_after_the_app_was_ended_still_listens() {
        let mock = Mock::default();
        let mut gate = Gate::resumed(true);
        assert!(gate.opened_settings());
        assert_eq!(gate.returned(&mock, MIC), Step::Listen);
        let mut fresh = Gate::resumed(false);
        assert_eq!(fresh.returned(&mock, MIC), Step::Nothing);
    }

    #[test]
    fn a_blocked_error_is_found_in_the_chain() {
        let error = anyhow::Error::new(Blocked(Need::ComputerSound)).context("hearing the computer's sound");
        assert_eq!(blocked(&error), Some(Need::ComputerSound));
        assert_eq!(blocked(&anyhow::anyhow!("no microphone")), None);
        let refused = anyhow::Error::new(cpal::Error::from(cpal::ErrorKind::PermissionDenied)).context("opening");
        assert!(refused_by_system(&refused));
        // As listen.rs says it: the refusal, the permission it was, and what was being done.
        assert_eq!(blocked(&refused.context(Blocked(Need::Microphone)).context("listening")), Some(Need::Microphone));
        assert!(!refused_by_system(&anyhow::anyhow!("no microphone")));
    }
}
