import AppKit

final class Monitor: NSObject, NSApplicationDelegate {
    private var item: NSStatusItem!
    private var running = false
    private let root = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Application Support/com.ojan.ojansuite/resources")
    private var timer: Timer?

    func applicationDidFinishLaunching(_ notification: Notification) {
        item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        item.button?.image = NSImage(systemSymbolName: "waveform.path.ecg", accessibilityDescription: "Ojan Resources")
        item.button?.imagePosition = .imageLeading
        item.button?.font = .monospacedDigitSystemFont(ofSize: 12, weight: .medium)
        render(nil)
        sample()
        timer = Timer.scheduledTimer(withTimeInterval: 60, repeats: true) { [weak self] _ in self?.sample() }
        timer?.tolerance = 3
        NSWorkspace.shared.notificationCenter.addObserver(self, selector: #selector(sample), name: NSWorkspace.didWakeNotification, object: nil)
    }

    @objc func sample() {
        guard !running else { return }
        running = true
        DispatchQueue.global(qos: .utility).async {
            let p = Process(), pipe = Pipe()
            p.executableURL = Bundle.main.executableURL!.deletingLastPathComponent().appendingPathComponent("resource-core")
            p.arguments = ["--background"]
            p.standardOutput = pipe
            var data: Data?
            do {
                try p.run()
                data = pipe.fileHandleForReading.readDataToEndOfFile()
                p.waitUntilExit()
            } catch { data = nil }
            let result = data
            DispatchQueue.main.async {
                self.running = false
                self.render(result)
            }
        }
    }

    private func render(_ data: Data?) {
        let m = NSMenu()
        func add(_ text: String, _ action: Selector? = nil) {
            let row = m.addItem(withTitle: text, action: action, keyEquivalent: "")
            row.target = self
        }
        func gb(_ value: Double) -> String { String(format: "%.1f GiB", value / 1073741824) }
        if let data, let d = (try? JSONSerialization.jsonObject(with: data)) as? [String:Any],
           let cpu = d["cpu"] as? Double, let used = d["used"] as? Double, let total = d["total"] as? Double,
           let swap = d["swap"] as? Double {
            let pressure = [1:"Normal",2:"Waspada",4:"Kritis"][d["pressure"] as? Int ?? 0] ?? "Tidak diketahui"
            item.button?.title = String(format: " %.0f%%", cpu)
            item.button?.toolTip = "CPU • RAM " + gb(used) + " • " + pressure
            add("Ojan Resources   •   " + pressure)
            add("RAM    " + gb(used) + " / " + gb(total))
            add("Swap   " + gb(swap))
            m.addItem(.separator())
            if let apps = d["apps"] as? [[String:Any]] {
                for app in apps.prefix(4) {
                    add((app["name"] as? String ?? "") + "     " + gb(app["ram"] as? Double ?? 0))
                }
            }
            m.addItem(.separator())
            if let state = (d["colima"] as? [String:Any])?["state"] as? [String:Any],
               let tier = state["tier"] as? Int, let at = state["sample"] as? Double,
               Date().timeIntervalSince1970 - at < 180 { add("Colima    \(tier) GiB") }
            let at = Date(timeIntervalSince1970: d["at"] as? Double ?? 0)
            add("Diperbarui " + DateFormatter.localizedString(from: at, dateStyle: .none, timeStyle: .medium))
        } else {
            item.button?.title = " —"
            add(data == nil ? "Ojan Resources" : "Sampel tidak tersedia")
        }
        m.addItem(.separator())
        add("Buka Resources di OjanSuite", #selector(showSuite))
        add("Perbarui sekarang", #selector(sample))
        add("Keluar dari monitor", #selector(quit))
        item.menu = m
    }

    @objc func showSuite() {
        do {
            try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
            try Data().write(to: root.appendingPathComponent("show-resources"), options: .atomic)
            let suite = URL(fileURLWithPath: "/Applications/OjanSuite.app")
            NSWorkspace.shared.openApplication(at: suite, configuration: .init()) { _, error in
                if let error { DispatchQueue.main.async { NSAlert(error: error).runModal() } }
            }
        } catch { NSAlert(error: error).runModal() }
    }
    @objc func quit() { NSApp.terminate(nil) }
}

let monitor = Monitor()
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
app.delegate = monitor
app.run()
