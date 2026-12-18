// A small native form for computer-use acceptance. It is the GUI under test, so
// its controls carry plain accessibility labels and nothing else helps an agent:
// no scripting hooks, no hints about how to drive it.
//
//   FormFixture --out <dir> --instance <id>      show the window, write ready.json
//   FormFixture --out <dir> --instance <id> --selftest
//                                                fill and save in-process, never shown
//
// Fields: Title, Subtitle, Notes (single-line), checkbox "Archive after saving",
// button "Save", status text "Save status". Save needs a non-empty Title and
// writes result.json; the status then reads "Saved".
import AppKit

struct Options {
    var out = ""
    var instance = "acceptance"
    var selftest = false
}

func parse() -> Options {
    var options = Options()
    var iterator = CommandLine.arguments.dropFirst().makeIterator()
    while let argument = iterator.next() {
        switch argument {
        case "--out": options.out = iterator.next() ?? ""
        case "--instance": options.instance = iterator.next() ?? options.instance
        case "--selftest": options.selftest = true
        default: FileHandle.standardError.write(Data("unknown argument \(argument)\n".utf8)); exit(2)
        }
    }
    if options.out.isEmpty { FileHandle.standardError.write(Data("--out is required\n".utf8)); exit(2) }
    return options
}

final class Form: NSObject, NSApplicationDelegate {
    let options: Options
    let window: NSWindow
    let title = NSTextField(), subtitle = NSTextField(), notes = NSTextField()
    let archive = NSButton(checkboxWithTitle: "Archive after saving", target: nil, action: nil)
    let save = NSButton(title: "Save", target: nil, action: nil)
    let status = NSTextField(labelWithString: "Not saved")

    init(_ options: Options) {
        self.options = options
        window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 520, height: 360),
            styleMask: [.titled, .closable], backing: .buffered, defer: false)
        super.init()
        window.title = "dog.codes Form Fixture - \(options.instance)"
        window.isReleasedWhenClosed = false
        let content = window.contentView!
        var y: CGFloat = 310
        for (label, field) in [("Title", title), ("Subtitle", subtitle), ("Notes", notes)] {
            let caption = NSTextField(labelWithString: label)
            caption.frame = NSRect(x: 24, y: y, width: 120, height: 22)
            field.frame = NSRect(x: 150, y: y - 2, width: 340, height: 26)
            field.setAccessibilityLabel(label)
            field.setAccessibilityIdentifier(label)
            field.placeholderString = ""
            content.addSubview(caption)
            content.addSubview(field)
            y -= 52
        }
        archive.frame = NSRect(x: 150, y: y, width: 260, height: 24)
        archive.setAccessibilityLabel("Archive after saving")
        y -= 56
        save.frame = NSRect(x: 150, y: y, width: 120, height: 32)
        save.bezelStyle = .rounded
        save.setAccessibilityLabel("Save")
        save.target = self
        save.action = #selector(saveReport)
        status.frame = NSRect(x: 150, y: y - 44, width: 340, height: 22)
        status.setAccessibilityLabel("Save status")
        content.addSubview(archive)
        content.addSubview(save)
        content.addSubview(status)
    }

    @objc func saveReport() {
        guard !title.stringValue.isEmpty else { status.stringValue = "Title is required"; return }
        let result: [String: Any] = [
            "title": title.stringValue, "subtitle": subtitle.stringValue,
            "notes": notes.stringValue, "archive": archive.state == .on,
            "instance": options.instance,
        ]
        do {
            let data = try JSONSerialization.data(withJSONObject: result, options: [.sortedKeys])
            try data.write(to: URL(fileURLWithPath: options.out).appendingPathComponent("result.json"))
            status.stringValue = "Saved"
        } catch {
            status.stringValue = "Could not save"
        }
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        let ready: [String: Any] = [
            "pid": ProcessInfo.processInfo.processIdentifier,
            "title": window.title, "instance": options.instance,
        ]
        if let data = try? JSONSerialization.data(withJSONObject: ready, options: [.sortedKeys]) {
            try? data.write(to: URL(fileURLWithPath: options.out).appendingPathComponent("ready.json"))
        }
    }
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
}

let options = parse()
try? FileManager.default.createDirectory(atPath: options.out, withIntermediateDirectories: true)
let app = NSApplication.shared
let form = Form(options)
if options.selftest {
    // Never shown, never activated: exercises the save logic and result format only.
    app.setActivationPolicy(.prohibited)
    form.title.stringValue = "Selftest title"
    form.subtitle.stringValue = "Selftest subtitle"
    form.notes.stringValue = "已核对"
    form.archive.state = .on
    form.saveReport()
    print(form.status.stringValue)
    exit(form.status.stringValue == "Saved" ? 0 : 1)
}
app.setActivationPolicy(.regular)
app.delegate = form
app.run()
