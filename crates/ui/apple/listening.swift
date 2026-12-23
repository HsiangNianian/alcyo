// What the iPad app and its widget extension both know about listening: the Live Activity's attributes, the App
// Group they share, and the App Intents behind the Live Activity's buttons and the Control Center control.
//
// One source compiled three times: into the AlcyoLive library the Rust program links (crates/ui/build.rs, with
// ALCYO_APP), into the host app Xcode builds only to extract the app's App Intents metadata (the same module name,
// AlcyoLive, so the metadata names the types the program carries), and into the widget extension (without
// ALCYO_APP). ActivityKit finds a Live Activity's widget by the attributes' type name, and the system an intent by
// its type name, so the names here must not change between the three.
//
// The intents are LiveActivityIntents: the system performs them in the app's process, launching it in the
// background if it is not running, never in the extension's. There they leave a command for the program, which
// reads it from its frame loop (alcyo_live_take_command in live_activity.swift).

import ActivityKit
import AppIntents
import Foundation
#if ALCYO_APP
import UIKit
import WidgetKit
#endif

/// A meeting being listened to, as the Lock Screen and Notification Center show it.
struct ListeningAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        /// The meeting's name; empty when it has none, which the widget says as "Meeting".
        var title: String
        /// When listening would have started had it never paused: the widget counts on from here while listening.
        var startedAt: Date
        /// Seconds listened, shown as they are while paused.
        var elapsed: Double
        var paused: Bool
        /// The latest line heard and who said it, either empty when there is none yet.
        var speaker: String
        var line: String
        /// The board waits for the app to come back (the local model may not draw in the background on this iPad);
        /// optional, so a state written before it decodes too.
        var boardWaits: Bool?
    }
}

/// What the app and the extension share through the App Group.
enum Listening {
    static let group = "group.app.alcyo.board"
    /// The Control Center control's kind, which the app asks WidgetKit to reload when listening starts or stops.
    static let controlKind = "app.alcyo.board.listen"
    private static let key = "listening"
    private static let heartbeatKey = "listeningHeartbeat"
    private static let staleAfter: TimeInterval = 180

    /// Whether the app is listening, as it last said: the control's value. Treated as off if the heartbeat is
    /// stale (e.g. after jetsam or crash without `applicationWillTerminate`).
    static var isOn: Bool {
        guard let defaults = UserDefaults(suiteName: group), defaults.bool(forKey: key) else { return false }
        let beat = defaults.double(forKey: heartbeatKey)
        guard beat > 0 else { return false }
        return Date().timeIntervalSince1970 - beat < staleAfter
    }

    static func set(_ on: Bool) {
        let defaults = UserDefaults(suiteName: group)
        defaults?.set(on, forKey: key)
        defaults?.set(on ? Date().timeIntervalSince1970 : 0, forKey: heartbeatKey)
        #if ALCYO_APP
        if #available(iOS 18.0, *) {
            ControlCenter.shared.reloadControls(ofKind: controlKind)
        }
        #endif
    }

    /// Refresh only the heartbeat timestamp while listening stays active, without reloading Control Center.
    static func touch() {
        guard let defaults = UserDefaults(suiteName: group), defaults.bool(forKey: key) else { return }
        defaults.set(Date().timeIntervalSince1970, forKey: heartbeatKey)
    }
}

#if ALCYO_APP
/// What an intent asks the program to do, in the order asked; the numbers are alcyo_live_take_command's.
enum Command: Int32 {
    case pause = 1
    case resume = 2
    case stop = 3
    case start = 4
}

enum Commands {
    private static let lock = NSLock()
    private static var waiting: [(command: Command, at: Date)] = []
    private static let startExpiresAfter: TimeInterval = 90

    static func push(_ command: Command) {
        lock.lock()
        if command == .stop {
            waiting.removeAll { $0.command == .start }
        }
        waiting.append((command, Date()))
        lock.unlock()
    }

    /// The oldest runnable command, or none. Expired `.start` commands are dropped, and while the app is not
    /// active a queued `.start` does not block later pause/resume/stop commands behind it.
    static func take(active: Bool) -> Command? {
        lock.lock()
        defer { lock.unlock() }
        let now = Date()
        waiting.removeAll {
            if $0.command == .start && now.timeIntervalSince($0.at) > startExpiresAfter {
                NSLog("Alcyo: dropped expired queued .start command")
                return true
            }
            return false
        }
        if active {
            return waiting.isEmpty ? nil : waiting.removeFirst().command
        }
        if let index = waiting.firstIndex(where: { $0.command != .start }) {
            return waiting.remove(at: index).command
        }
        return nil
    }
}
#endif

struct PauseListeningIntent: LiveActivityIntent {
    static var title: LocalizedStringResource = LocalizedStringResource("widget-pause", defaultValue: "Pause")
    static var isDiscoverable: Bool = false

    init() {}

    func perform() async throws -> some IntentResult {
        #if ALCYO_APP
        Commands.push(.pause)
        #endif
        return .result()
    }
}

struct ResumeListeningIntent: LiveActivityIntent {
    static var title: LocalizedStringResource = LocalizedStringResource("widget-resume", defaultValue: "Resume")
    static var isDiscoverable: Bool = false

    init() {}

    func perform() async throws -> some IntentResult {
        #if ALCYO_APP
        Commands.push(.resume)
        #endif
        return .result()
    }
}

struct StopListeningIntent: LiveActivityIntent {
    static var title: LocalizedStringResource = LocalizedStringResource("widget-stop", defaultValue: "Stop listening")
    static var isDiscoverable: Bool = false

    init() {}

    func perform() async throws -> some IntentResult {
        #if ALCYO_APP
        Commands.push(.stop)
        Listening.set(false)
        // Ended here too, so a Live Activity left by an app that is no longer listening (killed, say) goes at once.
        await LiveActivities.endAll()
        #endif
        return .result()
    }
}

/// The Control Center control's action (iPadOS 18+). Turned on, it brings the app to the front, where listening
/// starts, as the microphone cannot be opened from the background; turned off, it stops listening where it is.
struct ListenToggleIntent: SetValueIntent, LiveActivityIntent {
    static var title: LocalizedStringResource = LocalizedStringResource("widget-control-name", defaultValue: "Listen in Alcyo")
    static var isDiscoverable: Bool = false

    @Parameter(title: "Listening")
    var value: Bool

    init() {}

    func perform() async throws -> some IntentResult {
        #if ALCYO_APP
        if value {
            Commands.push(.start)
            let active = await MainActor.run { UIApplication.shared.applicationState == .active }
            if !active {
                throw needsToContinueInForegroundError()
            }
        } else {
            Commands.push(.stop)
            Listening.set(false)
        }
        #endif
        return .result()
    }
}

#if ALCYO_APP
extension ListenToggleIntent: ForegroundContinuableIntent {}

/// The app's Live Activities, changed one at a time in the order asked.
enum LiveActivities {
    static func endAll() async {
        for activity in Activity<ListeningAttributes>.activities {
            await activity.end(nil, dismissalPolicy: .immediate)
        }
    }
}
#endif
