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
// own text stays empty. It is no accessibility element, offers no edit menu and takes no handwriting (a Pencil touch
// ends it, leaving the Pencil to the board and Scribble). A hardware keyboard's key pressed on it gives GPUI's view the
// keys back there and then, the key going on to it. It ends when it stops being first responder, its scene leaves the
// foreground, or Rust ends it, and is hidden then, kept in its view for the next time.

import UIKit

/// Told as a keyboard is about to show while the stand-in is first responder: how far it reaches up the window's view,
/// and whether a touch other than the Pencil's has landed on the stand-in since it began.
private typealias Shown = @convention(c) (Double, Bool) -> Void
/// Asked before text is passed on to GPUI's view: whether the field the stand-in waits on is still the one focused.
private typealias Passes = @convention(c) () -> Bool
/// Asked as a hardware keyboard's key is pressed on the stand-in, first responder: whether GPUI was asked for the keys
/// back, there and then, for the field the stand-in waits on, still focused.
private typealias Keyed = @convention(c) () -> Bool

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
    private var keyed: Keyed?
    private var touchedSince = false
    /// The presses go on to GPUI's view: a hardware keyboard's key gave it the keys back.
    private var pressing = false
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

    /// Puts one over `frame` in `view`, GPUI's view, the one hidden there since it last ended if any, and makes it first
    /// responder; false when GPUI's text input view is not first responder there any more, the scene is not in front, or
    /// UIKit would not.
    static func begin(in view: UIView, frame: CGRect, shown: UnsafeRawPointer, passes: UnsafeRawPointer, keyed: UnsafeRawPointer) -> Bool {
        guard current == nil, !frame.isEmpty, UIApplication.shared.applicationState == .active,
              let scene = view.window?.windowScene, scene.activationState == .foregroundActive,
              let input = view.subviews.first(where: { NSStringFromClass(type(of: $0)) == "GPUITextInputView" && $0.isFirstResponder })
        else { return false }
        let field: StandIn
        if let before = view.subviews.first(where: { $0 is StandIn }) as? StandIn {
            field = before
            view.bringSubviewToFront(field)
        } else {
            field = StandIn(frame: frame)
            view.addSubview(field)
        }
        field.frame = frame
        field.touchedSince = false
        field.pressing = false
        field.keys = input
        field.shown = unsafeBitCast(shown, to: Shown.self)
        field.passes = unsafeBitCast(passes, to: Passes.self)
        field.keyed = unsafeBitCast(keyed, to: Keyed.self)
        field.isHidden = false
        // Watching before it becomes first responder: a keyboard shown for it then, untouched, ends it.
        current = field
        field.observe(scene, in: view)
        guard field.becomeFirstResponder() else {
            end()
            return false
        }
        return true
    }

    /// Ends `field`, or the one waiting, whichever it is: it lets go and is hidden, as a system field put by is, not taken
    /// out of its view while UIKit may still be moving the keyboard over to GPUI's view.
    static func end(_ field: StandIn? = nil) {
        guard let standing = current, field == nil || field === standing else { return }
        current = nil
        for observer in standing.observers {
            NotificationCenter.default.removeObserver(observer)
        }
        standing.observers = []
        standing.shown = nil
        standing.passes = nil
        standing.keyed = nil
        if standing.isFirstResponder {
            _ = standing.resignFirstResponder()
        }
        standing.text = nil
        standing.isHidden = true
    }

    private func observe(_ scene: UIWindowScene, in view: UIView) {
        let center = NotificationCenter.default
        observers = [
            center.addObserver(forName: UIResponder.keyboardWillShowNotification, object: nil, queue: .main) { [weak self, weak view] note in
                MainActor.assumeIsolated {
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
                    if let self { StandIn.end(self) }
                }
            },
        ]
    }

    func touched(by touch: UITouch) {
        if touch.type == .pencil {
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
        guard passes?() == true else { return }
        (keys as? UIKeyInput)?.insertText(text)
    }

    override func deleteBackward() {
        guard passes?() == true else { return }
        (keys as? UIKeyInput)?.deleteBackward()
    }

    /// A hardware keyboard's key pressed on it while it waits (the on-screen keyboard's keys are no presses): GPUI's view
    /// takes the keys back first, and the key's presses go on to it as UIKit gave them, for UIKit's text input to take
    /// there as it takes any, composed or not, so none is lost or taken twice. The key itself is not looked at or kept.
    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if !pressing, isFirstResponder, presses.contains(where: { $0.key != nil }), let keys, keyed?() == true {
            // gpui-pre-ios's own reconciliation, which it would run at the next turn: too late for this key.
            let reconcile = NSSelectorFromString("reconcileTextInput")
            if keys.responds(to: reconcile) {
                _ = keys.perform(reconcile)
            }
            pressing = keys.isFirstResponder
        }
        if pressing, let keys {
            keys.pressesBegan(presses, with: event)
        } else {
            super.pressesBegan(presses, with: event)
        }
    }

    override func pressesChanged(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if pressing, let keys {
            keys.pressesChanged(presses, with: event)
        } else {
            super.pressesChanged(presses, with: event)
        }
    }

    override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if pressing, let keys {
            keys.pressesEnded(presses, with: event)
        } else {
            super.pressesEnded(presses, with: event)
        }
    }

    override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if pressing, let keys {
            keys.pressesCancelled(presses, with: event)
        } else {
            super.pressesCancelled(presses, with: event)
        }
    }

    /// Not where a Pencil touch is, when UIKit says so as it looks for the view touched: the touch goes to the board.
    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        if let touches = event?.allTouches, !touches.isEmpty {
            if touches.contains(where: { $0.type == .pencil }) {
                return false
            }
        } else if event?.type == .hover || UIScribbleInteraction.isPencilInputExpected {
            return false
        }
        return super.point(inside: point, with: event)
    }

    override func resignFirstResponder() -> Bool {
        let resigned = super.resignFirstResponder()
        if resigned {
            // GPUI's view took the keys back, or something else did: nothing to wait for, and hidden as it lets go.
            StandIn.end(self)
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
/// `shown` (a C function, Shown) of each keyboard about to show while it waits, asking `passes` (Passes) before it
/// passes text on and `keyed` (Keyed) as a hardware keyboard's key is pressed on it. False when it was not put there
/// (see StandIn.begin), or before iPadOS 26. On the main thread.
@_cdecl("alcyo_keys_standby_begin")
public func alcyo_keys_standby_begin(_ view: UnsafeMutableRawPointer, _ x: Double, _ y: Double, _ width: Double, _ height: Double, _ shown: UnsafeRawPointer, _ passes: UnsafeRawPointer, _ keyed: UnsafeRawPointer) -> Bool {
    guard #available(iOS 26.0, *) else { return false }
    return MainActor.assumeIsolated {
        let view = Unmanaged<UIView>.fromOpaque(view).takeUnretainedValue()
        return StandIn.begin(in: view, frame: CGRect(x: x, y: y, width: width, height: height), shown: shown, passes: passes, keyed: keyed)
    }
}

/// Moves the stand-in that waits, as its field moves. On the main thread.
@_cdecl("alcyo_keys_standby_place")
public func alcyo_keys_standby_place(_ x: Double, _ y: Double, _ width: Double, _ height: Double) {
    MainActor.assumeIsolated {
        let frame = CGRect(x: x, y: y, width: width, height: height)
        if let standing = StandIn.current, !frame.isEmpty, standing.frame != frame {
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
