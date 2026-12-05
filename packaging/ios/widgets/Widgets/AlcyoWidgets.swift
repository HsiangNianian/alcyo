// Alcyo's widget extension (AlcyoWidgets.appex, inside Alcyo.app/PlugIns): the Live Activity the Lock Screen and
// Notification Center show while the app listens, and the Control Center control that starts and stops it
// (iPadOS 18+). What they share with the app, the attributes and the intents, is crates/ui/apple/listening.swift.
//
// Drawn as promo/mockup/float-1205 (C1) has it, in the app's palette (crates/ui/src/theme.rs): the paper card,
// the meeting's name with the red dot and the time, the latest line, then Pause / Resume and Stop listening.
// The strings are the app's `widget-` messages (strings.py).

import ActivityKit
import AppIntents
import SwiftUI
import UIKit
import WidgetKit

@main
struct AlcyoWidgets: WidgetBundle {
    var body: some Widget {
        ListeningLiveActivity()
        if #available(iOS 18.0, *) {
            ListenControl()
        }
    }
}

/// The app's colours, light and dark: `paper`, `text`, `muted`, `recording` and the soft fills of theme.rs.
enum Palette {
    static func color(_ light: UInt32, _ dark: UInt32) -> Color {
        Color(UIColor { $0.userInterfaceStyle == .dark ? rgb(dark) : rgb(light) })
    }

    private static func rgb(_ hex: UInt32) -> UIColor {
        UIColor(red: CGFloat((hex >> 16) & 0xff) / 255, green: CGFloat((hex >> 8) & 0xff) / 255, blue: CGFloat(hex & 0xff) / 255, alpha: 1)
    }

    static let paper = color(0xFBFBF9, 0x111111)
    static let text = color(0x111111, 0xF2F2F2)
    static let muted = color(0x555555, 0xC4C4C4)
    static let recording = color(0xE8432A, 0xFF5A36)
    static let quiet = color(0x999999, 0x777777)
    static let button = color(0xECECEC, 0x2A2A2A)
    static let stopFill = color(0xFDE8E4, 0x3A1A14)
    /// The mark's orange, as the app icon draws it.
    static let mark = Color(red: 0xE2 / 255, green: 0x51 / 255, blue: 0x2A / 255)
}

/// Alcyo's mark: the one stroke of the icon, on a white tile.
struct Mark: View {
    var body: some View {
        RoundedRectangle(cornerRadius: 6, style: .continuous)
            .fill(Color.white)
            .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).stroke(Color.black.opacity(0.15), lineWidth: 0.5))
            .overlay(Stroke().stroke(Palette.mark, style: StrokeStyle(lineWidth: 2.6, lineCap: .round, lineJoin: .round)).padding(3))
            .frame(width: 22, height: 22)
    }

    /// M5 21 C7 12 12 4 15 5 c3 1 -2 10 -6 11 c-3 1 0 -5 12 -1, on a 24-point square.
    struct Stroke: Shape {
        func path(in rect: CGRect) -> Path {
            let k = min(rect.width, rect.height) / 24
            func p(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: rect.minX + x * k, y: rect.minY + y * k) }
            var path = Path()
            path.move(to: p(5, 21))
            path.addCurve(to: p(15, 5), control1: p(7, 12), control2: p(12, 4))
            path.addCurve(to: p(9, 16), control1: p(18, 6), control2: p(13, 15))
            path.addCurve(to: p(21, 15), control1: p(6, 17), control2: p(9, 11))
            return path
        }
    }
}

/// How long it has listened: counting on by itself while listening, still while paused or stopped.
struct Elapsed: View {
    let state: ListeningAttributes.ContentState
    let running: Bool

    var body: some View {
        Group {
            if running {
                Text(timerInterval: state.startedAt...Date.distantFuture, countsDown: false)
            } else {
                Text(Duration.seconds(state.elapsed.rounded(.down)).formatted(.time(pattern: state.elapsed >= 3600 ? .hourMinuteSecond : .minuteSecond)))
            }
        }
        .font(.system(size: 13, weight: .medium, design: .monospaced))
        .monospacedDigit()
        .multilineTextAlignment(.trailing)
    }
}

struct ListeningView: View {
    let state: ListeningAttributes.ContentState
    /// The app has not updated it for minutes: killed, most likely, and no longer listening.
    let stale: Bool

    private var running: Bool { !state.paused && !stale }

    private var status: LocalizedStringKey {
        stale ? "widget-stopped" : state.paused ? "widget-paused" : "widget-listening"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Mark()
                Group {
                    if state.title.isEmpty { Text("widget-untitled") } else { Text(state.title) }
                }
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(Palette.text)
                .lineLimit(1)
                Spacer(minLength: 8)
                Circle()
                    .fill(running ? Palette.recording : Palette.quiet)
                    .frame(width: 8, height: 8)
                    .background(Circle().fill(running ? Palette.recording.opacity(0.18) : .clear).frame(width: 14, height: 14))
                Text(status)
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(Palette.muted)
                    .lineLimit(1)
                Elapsed(state: state, running: running)
                    .foregroundStyle(Palette.muted)
                    .frame(minWidth: 44, alignment: .trailing)
                    .fixedSize()
            }
            if !state.line.isEmpty {
                line
                    .font(.system(size: 14))
                    .foregroundStyle(Palette.muted)
                    .lineLimit(2)
            }
            HStack(spacing: 8) {
                if !stale {
                    if state.paused {
                        Button(intent: ResumeListeningIntent()) { Text("widget-resume").frame(maxWidth: .infinity) }
                            .buttonStyle(Pill(fill: Palette.button, ink: Palette.text))
                    } else {
                        Button(intent: PauseListeningIntent()) { Text("widget-pause").frame(maxWidth: .infinity) }
                            .buttonStyle(Pill(fill: Palette.button, ink: Palette.text))
                    }
                }
                Button(intent: StopListeningIntent()) { Text("widget-stop").frame(maxWidth: .infinity) }
                    .buttonStyle(Pill(fill: Palette.stopFill, ink: Palette.recording))
            }
        }
        .padding(16)
    }

    private var line: Text {
        state.speaker.isEmpty ? Text(state.line) : Text(state.speaker).bold().foregroundColor(Palette.text) + Text(" · ") + Text(state.line)
    }
}

/// The card's buttons: a soft rounded fill, the words in its ink.
struct Pill: ButtonStyle {
    let fill: Color
    let ink: Color

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 14, weight: .semibold))
            .foregroundStyle(ink)
            .padding(.vertical, 8)
            .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(fill))
            .opacity(configuration.isPressed ? 0.6 : 1)
    }
}

struct ListeningLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: ListeningAttributes.self) { context in
            ListeningView(state: context.state, stale: context.isStale)
                .activityBackgroundTint(Palette.paper)
                .activitySystemActionForegroundColor(Palette.text)
        } dynamicIsland: { context in
            // The iPad has no Dynamic Island; ActivityKit asks for one all the same.
            let running = !context.state.paused && !context.isStale
            return DynamicIsland {
                DynamicIslandExpandedRegion(.leading) { Mark() }
                DynamicIslandExpandedRegion(.trailing) { Elapsed(state: context.state, running: running).frame(maxWidth: 70) }
                DynamicIslandExpandedRegion(.bottom) {
                    Group {
                        if context.state.title.isEmpty { Text("widget-untitled") } else { Text(context.state.title) }
                    }
                    .lineLimit(1)
                }
            } compactLeading: {
                Circle().fill(running ? Palette.recording : Palette.quiet).frame(width: 8, height: 8)
            } compactTrailing: {
                Elapsed(state: context.state, running: running).frame(maxWidth: 52)
            } minimal: {
                Circle().fill(running ? Palette.recording : Palette.quiet).frame(width: 8, height: 8)
            }
        }
    }
}

/// Control Center's switch: on starts listening (bringing Alcyo to the front), off stops it.
@available(iOS 18.0, *)
struct ListenControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: Listening.controlKind, provider: Provider()) { on in
            ControlWidgetToggle("Alcyo", isOn: on, action: ListenToggleIntent()) { isOn in
                Label(isOn ? LocalizedStringKey("widget-listening") : LocalizedStringKey("widget-start"), systemImage: isOn ? "mic.fill" : "mic")
            }
            .tint(Palette.recording)
        }
        .displayName("widget-control-name")
        .description("widget-control-about")
    }

    struct Provider: ControlValueProvider {
        var previewValue: Bool { false }

        func currentValue() async throws -> Bool {
            Listening.isOn
        }
    }
}
