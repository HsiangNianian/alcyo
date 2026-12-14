// The local board model drawing while the iPad is away from Alcyo (another app in front, Picture in Picture, or the
// screen locked), called from Rust (crates/ui/src/background_draw.rs) through these C functions.
//
// iPadOS ends an app that uses the GPU in the background, and the local model runs on it (Metal, crates/llama). The
// one way it allows is a continued processing task (BackgroundTasks, iPadOS 26+) that asked for the GPU: the
// request is submitted in front, when listening starts (someone pressed Listen) or other work for the local model
// does (a summary, a tidy, lines queued to draw; background_draw.rs's Work), it runs while the app is in front
// and goes on when the app leaves, the system showing its progress, which a person can cancel. It needs:
// - BGTaskScheduler.supportedResources to have .gpu (not every iPad does; Apple publishes no list);
// - the com.apple.developer.background-tasks.continued-processing.gpu entitlement ("Background GPU Access" on the
//   App ID, signed in by packaging/ios/package.sh);
// - the identifier under BGTaskSchedulerPermittedIdentifiers in Info.plist (app.alcyo.board.draw.*) and the
//   `processing` background mode.
// Where any is missing, nothing is submitted and the local model waits in the background as before.
//
// The system expires a task whose progress stands still, and does not resume one it expired: Rust moves the progress
// on every few seconds while listening, and asks for a new task in front once one has ended (background_draw.rs's
// Planner). Ended by Alcyo, a task completes with success; only the system expiring it, or the person cancelling it
// from its progress view, completes it as failed.
//
// Each listening gets its own identifier, registered just before it is submitted: the system matches a submitted
// identifier to a handler registered for that identifier, and the same identifier cannot be registered twice.

import BackgroundTasks
import Foundation

/// What the task is doing, as alcyo_draw_task_state says it; the numbers are Rust's (background_draw.rs).
private enum TaskState: Int32 {
    case none = 0
    /// Submitted, not yet started by the system.
    case waiting = 1
    /// Running, with the GPU: the local model may draw in the background.
    case running = 2
    /// Refused, cancelled from the system's progress view, or expired: the local model must stop in the background.
    case ended = 3
}

private final class DrawTask {
    static let shared = DrawTask()
    private let lock = NSLock()
    private var state = TaskState.none
    private var identifier: String?
    /// The BGContinuedProcessingTask, when it runs (typed loosely: the class is iPadOS 26's).
    private var task: AnyObject?
    /// The progress last asked for, applied when the task starts if it was asked for before.
    private var progress: (done: Int64, total: Int64, title: String, subtitle: String)?
    private var serial = 0

    var current: TaskState {
        lock.lock()
        defer { lock.unlock() }
        return state
    }

    static var supported: Bool {
        if #available(iOS 26.0, *) {
            return BGTaskScheduler.supportedResources.contains(.gpu)
        }
        return false
    }

    func begin(title: String, subtitle: String) -> Bool {
        guard #available(iOS 26.0, *), DrawTask.supported else { return false }
        end()
        lock.lock()
        serial += 1
        let id = "app.alcyo.board.draw.\(ProcessInfo.processInfo.processIdentifier).\(serial)"
        identifier = id
        state = .waiting
        progress = nil
        lock.unlock()
        let registered = BGTaskScheduler.shared.register(forTaskWithIdentifier: id, using: nil) { [weak self] task in
            guard let self, let task = task as? BGContinuedProcessingTask else {
                task.setTaskCompleted(success: false)
                return
            }
            self.started(task, id: id)
        }
        guard registered else {
            NSLog("Alcyo: background drawing: could not register %@", id)
            settle(id, .ended)
            return false
        }
        let request = BGContinuedProcessingTaskRequest(identifier: id, title: title, subtitle: subtitle)
        request.requiredResources = .gpu
        // Now or not at all: queued, it could start after the app has already left.
        request.strategy = .fail
        do {
            try BGTaskScheduler.shared.submit(request)
            return true
        } catch {
            NSLog("Alcyo: background drawing: not submitted: %@", String(describing: error))
            settle(id, .ended)
            return false
        }
    }

    @available(iOS 26.0, *)
    private func started(_ task: BGContinuedProcessingTask, id: String) {
        lock.lock()
        guard identifier == id, state == .waiting else {
            lock.unlock()
            task.setTaskCompleted(success: true)
            return
        }
        self.task = task
        state = .running
        let asked = progress
        lock.unlock()
        task.expirationHandler = { [weak self] in
            // Cancelled from the system's progress view, or ended by the system: Rust stops the local model at its
            // next look (every 33 ms), before it asks the GPU for anything more.
            NSLog("Alcyo: background drawing: expired")
            self?.settle(id, .ended)
            task.setTaskCompleted(success: false)
        }
        task.progress.totalUnitCount = 1
        if let asked {
            apply(asked, to: task)
        }
    }

    @available(iOS 26.0, *)
    private func apply(_ progress: (done: Int64, total: Int64, title: String, subtitle: String), to task: BGContinuedProcessingTask) {
        task.progress.totalUnitCount = max(progress.total, 1)
        task.progress.completedUnitCount = min(progress.done, max(progress.total, 1))
        // What it is for may change under one task (listening stopped, then the summary written): said in the title.
        task.updateTitle(progress.title.isEmpty ? task.title : progress.title, subtitle: progress.subtitle)
    }

    func report(done: Int64, total: Int64, title: String, subtitle: String) {
        lock.lock()
        progress = (done, total, title, subtitle)
        let task = self.task
        lock.unlock()
        if #available(iOS 26.0, *), let task = task as? BGContinuedProcessingTask {
            apply((done, total, title, subtitle), to: task)
        }
    }

    /// The work for the local model is over (listening stopped, the board caught up, the summary written): the
    /// task is done.
    func end() {
        lock.lock()
        let (task, id, state) = (self.task, identifier, self.state)
        self.task = nil
        identifier = nil
        self.state = .none
        progress = nil
        lock.unlock()
        guard #available(iOS 26.0, *) else { return }
        if let task = task as? BGContinuedProcessingTask {
            task.setTaskCompleted(success: true)
        } else if state == .waiting, let id {
            BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: id)
        }
    }

    private func settle(_ id: String, _ to: TaskState) {
        lock.lock()
        if identifier == id {
            state = to
            if to == .ended {
                task = nil
            }
        }
        lock.unlock()
    }
}

private func text(_ pointer: UnsafePointer<CChar>?) -> String {
    pointer.map { String(cString: $0) } ?? ""
}

/// Whether this iPad lets a continued processing task use the GPU in the background.
@_cdecl("alcyo_draw_task_supported")
public func alcyo_draw_task_supported() -> Bool {
    DrawTask.supported
}

/// Ask for the task, ending any before it; false when it was not submitted. Called in front, as listening or other
/// work for the local model starts.
@_cdecl("alcyo_draw_task_begin")
public func alcyo_draw_task_begin(_ title: UnsafePointer<CChar>?, _ subtitle: UnsafePointer<CChar>?) -> Bool {
    DrawTask.shared.begin(title: text(title), subtitle: text(subtitle))
}

/// How far the work has got: `done` of `total`, under `title`, said in `subtitle` in the system's progress view.
@_cdecl("alcyo_draw_task_progress")
public func alcyo_draw_task_progress(_ done: Int64, _ total: Int64, _ title: UnsafePointer<CChar>?, _ subtitle: UnsafePointer<CChar>?) {
    DrawTask.shared.report(done: done, total: total, title: text(title), subtitle: text(subtitle))
}

/// End the task: the local model's work is done (listening stopped, the board caught up, nothing else asked of it).
@_cdecl("alcyo_draw_task_end")
public func alcyo_draw_task_end() {
    DrawTask.shared.end()
}

/// The task's state: see TaskState.
@_cdecl("alcyo_draw_task_state")
public func alcyo_draw_task_state() -> Int32 {
    DrawTask.shared.current.rawValue
}
