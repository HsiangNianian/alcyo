// The host app Xcode builds beside the widget extension, only so it extracts the app's App Intents metadata
// (Metadata.appintents), which no other tool here makes: package.sh copies that file into Alcyo.app, whose program is
// Rust and links the same Swift (crates/ui/apple, module AlcyoLive, as this target's) through crates/ui/build.rs.
// This app itself is thrown away.

import SwiftUI

@main
struct IntentsHost: App {
    var body: some Scene {
        WindowGroup {
            Text("Alcyo")
        }
    }
}
