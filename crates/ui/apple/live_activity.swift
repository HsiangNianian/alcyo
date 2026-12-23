// The iPad app's side of its Live Activity, called from Rust (crates/ui/src/live_activity.rs) through these C
// functions: ActivityKit is Swift only. Built with listening.swift into the AlcyoLive static library
// (crates/ui/build.rs); not part of the widget extension.
//
// The activity is started when listening starts, in the foreground, as ActivityKit asks, updated from here as
// listening goes on (no push), and ended when it stops or the app quits. Each update carries a stale date a few
// minutes on, renewed while the app runs, so an activity outliving a killed app says it is no longer listening.

import ActivityKit
import AppIntents
import Foundation
import UIKit

private enum Op {
    case show(ListeningAttributes.ContentState)
    case end(DispatchSemaphore?)
}

/// One queue, so an update never overtakes the start or the end before it.
private final class Queue {
    static let shared = Queue()
    let ops: AsyncStream<Op>.Continuation

    private init() {
        let (stream, continuation) = AsyncStream.makeStream(of: Op.self)
        ops = continuation
        Task.detached {
            for await op in stream {
                await Queue.apply(op)
            }
        }
    }

    /// How long an update holds before the widget says listening stopped: longer than the app waits between them.
    static let staleAfter: TimeInterval = 180

    static func apply(_ op: Op) async {
        switch op {
        case .show(let state):
            let content = ActivityContent(state: state, staleDate: Date().addingTimeInterval(staleAfter))
            let running = Activity<ListeningAttributes>.activities.filter { $0.activityState == .active || $0.activityState == .stale }
            if let activity = running.first {
                await activity.update(content)
                for extra in running.dropFirst() {
                    await extra.end(nil, dismissalPolicy: .immediate)
                }
            } else if ActivityAuthorizationInfo().areActivitiesEnabled {
                do {
                    _ = try Activity.request(attributes: ListeningAttributes(), content: content, pushType: nil)
                } catch {
                    NSLog("Alcyo: no Live Activity: %@", String(describing: error))
                }
            }
        case .end(let done):
            await LiveActivities.endAll()
            done?.signal()
        }
    }
}

private func text(_ pointer: UnsafePointer<CChar>?) -> String {
    pointer.map { String(cString: $0) } ?? ""
}

/// Start the Live Activity, or update the one there is.
@_cdecl("alcyo_live_show")
public func alcyo_live_show(_ title: UnsafePointer<CChar>?, _ speaker: UnsafePointer<CChar>?, _ line: UnsafePointer<CChar>?, _ elapsed: Double, _ paused: Bool, _ boardWaits: Bool) {
    Listening.touch()
    let state = ListeningAttributes.ContentState(
        title: text(title), startedAt: Date().addingTimeInterval(-elapsed), elapsed: elapsed, paused: paused, speaker: text(speaker), line: text(line),
        boardWaits: boardWaits)
    Queue.shared.ops.yield(.show(state))
}

/// End every Live Activity of the app's, waiting up to `wait_ms` for it (the app may be quitting).
@_cdecl("alcyo_live_end")
public func alcyo_live_end(_ waitMs: Int32) {
    let done = waitMs > 0 ? DispatchSemaphore(value: 0) : nil
    Queue.shared.ops.yield(.end(done))
    if let done {
        _ = done.wait(timeout: .now() + .milliseconds(Int(waitMs)))
    }
}

/// The next command an intent left (see Command in listening.swift), or 0. Called on the main thread.
@_cdecl("alcyo_live_take_command")
public func alcyo_live_take_command() -> Int32 {
    let active = Thread.isMainThread && UIApplication.shared.applicationState == .active
    return Commands.take(active: active)?.rawValue ?? 0
}

/// Say whether the app is listening, for the Control Center control.
@_cdecl("alcyo_live_set_listening")
public func alcyo_live_set_listening(_ on: Bool) {
    Listening.set(on)
}

/// The intents, named once so the linker keeps them: nothing else in the program refers to them, and the system
/// finds them in it by name when it performs one.
@_cdecl("alcyo_live_intents")
public func alcyo_live_intents() -> Int32 {
    let intents: [any AppIntent.Type] = [PauseListeningIntent.self, ResumeListeningIntent.self, StopListeningIntent.self, ListenToggleIntent.self]
    return Int32(intents.count)
}
