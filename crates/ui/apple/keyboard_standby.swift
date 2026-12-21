// The on-screen keyboard put away by the person while a text field is being typed in, on iPadOS 26 and later, called
// from Rust (crates/ui/src/platform.rs's keyboard standby) through these C functions.
//
// GPUI types through one hidden view of its own (gpui-pre-ios's GPUITextInputView, a UIKeyInput). Once the keyboard's
// hide key has put the keyboard away with that view first responder, iPadOS 26 brings no keyboard back for it on a
// tap, nor for any view that becomes first responder after the tap. A system text field that is first responder
// before the tap does bring it back. So, the keyboard put away, an empty, invisible UITextField stands over the field
// being typed in, first responder, and waits: the person's tap on the field lands on it and the keyboard comes; as it
// comes, Rust has GPUI ask for it again, its view becomes first responder and this one lets go.
//
// It keeps nothing. What reaches it goes on to GPUI's view at once (UIKeyInput's insertText and deleteBackward) and its
// own text stays empty. It is no accessibility element, offers no edit menu, takes no handwriting (a Pencil touch ends
// it, leaving the Pencil to the board and Scribble) and is never there with a hardware keyboard. It ends when it stops
// being first responder, its scene leaves the foreground, a hardware keyboard comes, or Rust ends it.

import GameController
import UIKit

/// Told as a keyboard is about to show while the stand-in is first responder: how far it reaches up the window's view,
/// and whether a touch other than the Pencil's has landed on the stand-in since it began.
private typealias Shown = @convention(c) (Double, Bool) -> Void
/// Asked before text is passed on to GPUI's view: whether the field the stand-in waits on is still the one focused.
private typealias Passes = @convention(c) () -> Bool

/// QA only (qa/pad-handwriting-sim, reverted after): a line for the app's keyboard log, given only when Rust turned
/// it on (ALCYO_KEYBOARD_LOG=1): booleans and geometry, never text.
private typealias Say = @convention(c) (UnsafePointer<CChar>) -> Void
private var saying: Say?

private func said(_ line: @autoclosure () -> String) {
    guard let saying else { return }
    line().withCString { saying($0) }
}

private func r(_ rect: CGRect) -> String {
    String(format: "%.1f,%.1f %.1fx%.1f", rect.minX, rect.minY, rect.width, rect.height)
}

private func gpuiFirst(_ view: UIView?) -> Bool {
    view?.subviews.contains(where: { NSStringFromClass(type(of: $0)) == "GPUITextInputView" && $0.isFirstResponder }) == true
}

/// The stand-in's delegates, apart from it: a UITextField is its own recognizers' delegate.
@MainActor
private final class Watch: NSObject, UIGestureRecognizerDelegate, UIScribbleInteractionDelegate, UITextFieldDelegate {
    weak var field: StandIn?

    /// Sees each touch as it begins and takes none: the field's own tap brings the keyboard.
    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        field?.touched(by: touch)
        return false
    }

    func scribbleInteraction(_ interaction: UIScribbleInteraction, shouldBeginAt location: CGPoint) -> Bool {
        false
    }

    /// Text put in otherwise than by a key (dictation, a correction), passed on as the keys are.
    func textField(_ textField: UITextField, shouldChangeCharactersIn range: NSRange, replacementString string: String) -> Bool {
        field?.pass(string)
        return false
    }
}

@MainActor
private final class StandIn: UITextField {
    /// The one waiting, if any.
    static var current: StandIn?

    /// GPUI's text input view, which the keys go to.
    private weak var keys: UIView?
    private var shown: Shown?
    private var passes: Passes?
    private var touchedSince = false
    private let watch = Watch()
    private var observers: [NSObjectProtocol] = []

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        textColor = .clear
        tintColor = .clear
        borderStyle = .none
        autocorrectionType = .no
        autocapitalizationType = .none
        spellCheckingType = .no
        smartQuotesType = .no
        smartDashesType = .no
        smartInsertDeleteType = .no
        inlinePredictionType = .no
        textContentType = nil
        isSecureTextEntry = false
        isAccessibilityElement = false
        accessibilityElementsHidden = true
        inputAssistantItem.leadingBarButtonGroups = []
        inputAssistantItem.trailingBarButtonGroups = []
        watch.field = self
        delegate = watch
        let seen = UIGestureRecognizer(target: nil, action: nil)
        seen.cancelsTouchesInView = false
        seen.delaysTouchesBegan = false
        seen.delaysTouchesEnded = false
        seen.delegate = watch
        addGestureRecognizer(seen)
        addInteraction(UIScribbleInteraction(delegate: watch))
    }

    required init?(coder: NSCoder) {
        return nil
    }

    /// Puts one over `frame` in `view`, GPUI's view, and makes it first responder; false when GPUI's text input view is
    /// not first responder there any more, the scene is not in front, a hardware keyboard is there, or UIKit would not.
    static func begin(in view: UIView, frame: CGRect, shown: UnsafeRawPointer, passes: UnsafeRawPointer) -> Bool {
        // QA only: each guard, read before it is judged.
        let inputs = view.subviews.filter { NSStringFromClass(type(of: $0)) == "GPUITextInputView" }
        said("begin: current_nil=\(current == nil) frame=\(r(frame)) empty=\(frame.isEmpty) hardware_keyboard=\(GCKeyboard.coalesced != nil) app_active=\(UIApplication.shared.applicationState == .active) scene=\(view.window?.windowScene.map { String($0.activationState.rawValue) } ?? "none") foreground_active=\(view.window?.windowScene?.activationState == .foregroundActive) gpui_inputs=\(inputs.count) gpui_first=\(inputs.contains(where: { $0.isFirstResponder })) view_bounds=\(r(view.bounds))")
        // QA only, a control (to revert): a hardware keyboard said by GCKeyboard.coalesced is logged above, not refused.
        guard current == nil, !frame.isEmpty, UIApplication.shared.applicationState == .active,
              let scene = view.window?.windowScene, scene.activationState == .foregroundActive,
              let input = view.subviews.first(where: { NSStringFromClass(type(of: $0)) == "GPUITextInputView" && $0.isFirstResponder })
        else {
            said("begin: refused by a guard")
            return false
        }
        let field = StandIn(frame: frame)
        field.keys = input
        field.shown = unsafeBitCast(shown, to: Shown.self)
        field.passes = unsafeBitCast(passes, to: Passes.self)
        view.addSubview(field)
        // Watching before it becomes first responder: a keyboard shown for it then, untouched, ends it.
        current = field
        field.observe(scene, in: view)
        let became = field.becomeFirstResponder()
        said("begin: become=\(became) stand_in_first=\(field.isFirstResponder) gpui_first=\(input.isFirstResponder) frame=\(r(field.frame))")
        guard became else {
            said("end: become failed")
            end()
            return false
        }
        return true
    }

    /// Ends `field`, or the one waiting, whichever it is: it lets go and leaves its view.
    static func end(_ field: StandIn? = nil) {
        guard let standing = current, field == nil || field === standing else { return }
        said("end: stand_in_first=\(standing.isFirstResponder) gpui_first=\(gpuiFirst(standing.superview))")
        current = nil
        for observer in standing.observers {
            NotificationCenter.default.removeObserver(observer)
        }
        standing.observers = []
        standing.shown = nil
        standing.passes = nil
        if standing.isFirstResponder {
            _ = standing.resignFirstResponder()
        }
        standing.text = nil
        standing.removeFromSuperview()
    }

    private func observe(_ scene: UIWindowScene, in view: UIView) {
        let center = NotificationCenter.default
        observers = [
            center.addObserver(forName: UIResponder.keyboardWillShowNotification, object: nil, queue: .main) { [weak self, weak view] note in
                MainActor.assumeIsolated {
                    if let self, let view, let end = (note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue)?.cgRectValue,
                       let screen = view.window?.windowScene?.screen {
                        let top = view.convert(end, from: screen.coordinateSpace).minY
                        said("willshow: stand_in_first=\(self.isFirstResponder) touched=\(self.touchedSince) covered=\(String(format: "%.1f", view.bounds.maxY - top)) gpui_first=\(gpuiFirst(view))")
                    }
                    guard let self, let view, self.isFirstResponder, let shown = self.shown,
                          let end = (note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue)?.cgRectValue,
                          let screen = view.window?.windowScene?.screen
                    else { return }
                    let top = view.convert(end, from: screen.coordinateSpace).minY
                    shown(Double(view.bounds.maxY - top), self.touchedSince)
                }
            },
            center.addObserver(forName: UIScene.willDeactivateNotification, object: scene, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated {
                    said("end reason: the scene leaves the foreground")
                    if let self { StandIn.end(self) }
                }
            },
            center.addObserver(forName: .GCKeyboardDidConnect, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated {
                    // QA only, a control (to revert): logged, the stand-in kept.
                    said("hardware keyboard connected: coalesced=\(GCKeyboard.coalesced != nil) stand_in=\(self != nil) stand_in_first=\(self?.isFirstResponder == true) ignored")
                }
            },
        ]
    }

    func touched(by touch: UITouch) {
        said("touch: type=\(touch.type.rawValue) at=\(touch.location(in: superview)) stand_in_first=\(isFirstResponder)")
        if touch.type == .pencil {
            said("end reason: the Pencil")
            // The Pencil is the board's and Scribble's: one UIKit did not say of as it looked for the view touched ends
            // this, and the next stroke reaches them.
            DispatchQueue.main.async { StandIn.end(self) }
        } else {
            touchedSince = true
        }
    }

    func pass(_ text: String) {
        if text.isEmpty {
            deleteBackward()
        } else {
            insertText(text)
        }
    }

    override func insertText(_ text: String) {
        said("insert: stand_in_first=\(isFirstResponder)")
        guard passes?() == true else { return }
        (keys as? UIKeyInput)?.insertText(text)
    }

    override func deleteBackward() {
        said("delete: stand_in_first=\(isFirstResponder)")
        guard passes?() == true else { return }
        (keys as? UIKeyInput)?.deleteBackward()
    }

    /// Not where a Pencil touch is, when UIKit says so as it looks for the view touched: the touch goes to the board.
    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        if event?.allTouches?.contains(where: { $0.type == .pencil }) == true {
            said("point_inside: false (Pencil) at=\(convert(point, to: superview))")
            return false
        }
        let inside = super.point(inside: point, with: event)
        if inside {
            said("point_inside: true at=\(convert(point, to: superview)) frame=\(r(frame)) stand_in_first=\(isFirstResponder)")
        }
        return inside
    }

    override func resignFirstResponder() -> Bool {
        let resigned = super.resignFirstResponder()
        said("resign: resigned=\(resigned) current=\(StandIn.current === self)")
        if resigned {
            // GPUI's view took the keys back, or something else did: nothing to wait for.
            DispatchQueue.main.async {
                said("end reason: the stand-in resigned; gpui_first=\(gpuiFirst(self.superview))")
                StandIn.end(self)
            }
        }
        return resigned
    }

    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        false
    }

    override func caretRect(for position: UITextPosition) -> CGRect {
        .zero
    }
}

/// Puts the stand-in over `x, y, width, height` (in the view's points) in `view`, GPUI's view of a window, telling
/// `shown` (a C function, Shown) of each keyboard about to show while it waits and asking `passes` (Passes) before it
/// passes text on. False when it was not put there (see StandIn.begin), or before iPadOS 26. On the main thread.
@_cdecl("alcyo_keys_standby_begin")
public func alcyo_keys_standby_begin(_ view: UnsafeMutableRawPointer, _ x: Double, _ y: Double, _ width: Double, _ height: Double, _ shown: UnsafeRawPointer, _ passes: UnsafeRawPointer) -> Bool {
    guard #available(iOS 26.0, *) else { return false }
    return MainActor.assumeIsolated {
        let view = Unmanaged<UIView>.fromOpaque(view).takeUnretainedValue()
        return StandIn.begin(in: view, frame: CGRect(x: x, y: y, width: width, height: height), shown: shown, passes: passes)
    }
}

/// Moves the stand-in that waits, as its field moves. On the main thread.
@_cdecl("alcyo_keys_standby_place")
public func alcyo_keys_standby_place(_ x: Double, _ y: Double, _ width: Double, _ height: Double) {
    MainActor.assumeIsolated {
        let frame = CGRect(x: x, y: y, width: width, height: height)
        if let standing = StandIn.current, !frame.isEmpty, standing.frame != frame {
            said("place: \(r(standing.frame)) to \(r(frame)) stand_in_first=\(standing.isFirstResponder) in_window=\(standing.window != nil)")
            standing.frame = frame
        }
    }
}

/// Ends the stand-in, if one waits. On the main thread.
@_cdecl("alcyo_keys_standby_end")
public func alcyo_keys_standby_end() {
    MainActor.assumeIsolated {
        StandIn.end()
    }
}

/// Whether a stand-in waits, first responder. On the main thread.
@_cdecl("alcyo_keys_standby_active")
public func alcyo_keys_standby_active() -> Bool {
    MainActor.assumeIsolated {
        StandIn.current?.isFirstResponder == true
    }
}

/// QA only: the app's keyboard log takes the stand-in's lines through `say` (a C function taking a C string).
@_cdecl("alcyo_keys_standby_log")
public func alcyo_keys_standby_log(_ say: UnsafeRawPointer) {
    saying = unsafeBitCast(say, to: Say.self)
}
