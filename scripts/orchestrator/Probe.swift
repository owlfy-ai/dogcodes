#if os(iOS)
import SwiftUI

@main
struct OrderProbe: App {
    @State private var label = "Loading"
    var body: some Scene {
        WindowGroup {
            Text(label).font(.headline).padding().task {
                let args = CommandLine.arguments
                guard args.count >= 3, args[1].hasPrefix("http://127.0.0.1:") else { return }
                let role = "phone"
                do {
                    let base = args[1] + "/" + args[2]
                    let (data, _) = try await URLSession.shared.data(from: URL(string: base + "/" + role)!)
                    let result = String(decoding: data, as: UTF8.self)
                    guard result == args[2] + " PAID" else { return }
                    label = result
                    try await Task.sleep(for: .milliseconds(400))
                    _ = try await URLSession.shared.data(from: URL(string: base + "/" + role + "/confirmed")!)
                } catch { label = "Unavailable" }
            }
        }
    }
}
#else
import AppKit
@main
struct DesktopProbe {
    @MainActor static func main() {
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        let field = NSTextField(labelWithString: "Loading")
        let window = NSWindow(contentRect: NSRect(x: 32, y: 32, width: 460, height: 120),
                              styleMask: [.titled], backing: .buffered, defer: false)
        window.title = "DogCodes · Synthetic order"
        window.contentView = field
        window.orderFrontRegardless()
        let args = CommandLine.arguments
        guard args.count == 3, args[1].hasPrefix("http://127.0.0.1:") else { return }
        let api = args[1] + "/" + args[2] + "/desktop"
        Task { @MainActor in
            do {
                let (data, _) = try await URLSession.shared.data(from: URL(string: api)!)
                field.stringValue = String(decoding: data, as: UTF8.self)
                window.displayIfNeeded()
                guard field.stringValue == args[2] + " PAID" else { exit(2) }
                try await Task.sleep(for: .milliseconds(500))
                _ = try await URLSession.shared.data(from: URL(string: api + "/confirmed")!)
            } catch { print(error); exit(3) }
        }
        app.run()
    }
}
#endif
