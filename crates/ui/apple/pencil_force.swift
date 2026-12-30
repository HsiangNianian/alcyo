// Passive Apple Pencil force observer for Alcyo on iPadOS.
//
// GPUI delivers active drags through `TouchDragEvent`, which omits raw UITouch force. This recognizer sits on
// GPUI's Metal view with `cancelsTouchesInView = false`, `delaysTouchesBegan = false`, `delaysTouchesEnded = false`
// and never transitions to `.began` or `.recognized`, so it never interferes with GPUI touches, Scribble, pinch or
// pan. Because UIKit delivers touches to gesture recognizers before `UIView.touchesBegan/touchesMoved`, `latestForce`
// holds the live normalized Apple Pencil pressure (0.0...1.0) as GPUI processes each stroke point.

import UIKit

@MainActor
private final class PencilForceRecognizer: UIGestureRecognizer, UIGestureRecognizerDelegate {
    static var latestForce: Float = -1.0

    override init(target: Any?, action: Selector?) {
        super.init(target: target, action: action)
        cancelsTouchesInView = false
        delaysTouchesBegan = false
        delaysTouchesEnded = false
        requiresExclusiveTouchType = false
        allowedTouchTypes = [NSNumber(value: UITouch.TouchType.pencil.rawValue)]
        delegate = self
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith otherGestureRecognizer: UIGestureRecognizer) -> Bool {
        true
    }

    private func record(_ touches: Set<UITouch>) {
        for touch in touches where touch.type == .pencil {
            let maxForce = touch.maximumPossibleForce
            if maxForce > 0 {
                let normalized = min(max(touch.force / maxForce, 0), 1)
                Self.latestForce = Float(normalized)
                return
            }
        }
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        record(touches)
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
        record(touches)
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
        if touches.contains(where: { $0.type == .pencil }) {
            Self.latestForce = -1.0
        }
        state = .failed
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
        if touches.contains(where: { $0.type == .pencil }) {
            Self.latestForce = -1.0
        }
        state = .failed
    }

    override func reset() {
        super.reset()
        Self.latestForce = -1.0
    }
}

/// Attaches the passive Apple Pencil force observer to `view` once. On the main thread.
@_cdecl("alcyo_pencil_force_install")
public func alcyo_pencil_force_install(_ view: UnsafeMutableRawPointer) {
    MainActor.assumeIsolated {
        let view = Unmanaged<UIView>.fromOpaque(view).takeUnretainedValue()
        if view.gestureRecognizers?.contains(where: { $0 is PencilForceRecognizer }) == true {
            return
        }
        view.addGestureRecognizer(PencilForceRecognizer(target: nil, action: nil))
    }
}

/// Returns the latest normalized Apple Pencil force (0.0...1.0), or -1.0 when no Pencil touch with force is active.
@_cdecl("alcyo_pencil_force")
public func alcyo_pencil_force() -> Float {
    MainActor.assumeIsolated {
        PencilForceRecognizer.latestForce
    }
}
