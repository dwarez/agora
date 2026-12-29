import AppKit

@main
@MainActor
final class AgoraMenu: NSObject, NSApplicationDelegate, NSMenuDelegate {
    static func main() {
        let app = NSApplication.shared
        let delegate = AgoraMenu()
        app.setActivationPolicy(.accessory)
        app.delegate = delegate
        withExtendedLifetime(delegate) { app.run() }
    }

    private let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
    private let status = NSMenuItem(title: "Checking Agora…", action: nil, keyEquivalent: "")
    private let open = NSMenuItem(title: "Open Dashboard", action: #selector(openDashboard), keyEquivalent: "")
    private let service = "gui/\(getuid())/local.agora.service"
    private var check: URLSessionDataTask?

    func applicationDidFinishLaunching(_ notification: Notification) {
        guard let url = Bundle.main.url(forResource: "agora", withExtension: "svg"),
              let icon = NSImage(contentsOf: url) else {
            fatalError("Missing Agora menu icon")
        }
        icon.isTemplate = true
        icon.size = NSSize(width: 18, height: 18)
        item.button?.image = icon
        item.button?.setAccessibilityLabel("Agora")
        item.button?.toolTip = "Agora"
        let menu = NSMenu()
        menu.delegate = self
        menu.autoenablesItems = false
        status.isEnabled = false
        menu.addItem(status)
        menu.addItem(.separator())
        open.target = self
        menu.addItem(open)
        menu.addItem(withTitle: "Restart Service…", action: #selector(restart), keyEquivalent: "").target = self
        menu.addItem(.separator())
        menu.addItem(withTitle: "Quit Menu Bar App", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        item.menu = menu
    }

    func menuWillOpen(_ menu: NSMenu) {
        check?.cancel()
        status.title = "Checking Agora…"
        open.isEnabled = false
        let url = URL(string: "http://127.0.0.1:4747/health")!
        let request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 2)
        check = URLSession.shared.dataTask(with: request) { [weak self] data, response, error in
            if (error as? URLError)?.code == .cancelled { return }
            let health = data.flatMap { try? JSONDecoder().decode([String: String].self, from: $0) }
            let online = (response as? HTTPURLResponse)?.statusCode == 200 && response?.url == url && health?["status"] == "ok"
            RunLoop.main.perform(inModes: [.common]) { [weak self] in
                MainActor.assumeIsolated {
                    self?.status.title = online ? "Agora is running" : "Agora is offline"
                    self?.open.isEnabled = online
                }
            }
        }
        check?.resume()
    }

    private func run(_ executable: URL, _ arguments: [String]) {
        let task = Process()
        task.executableURL = executable
        task.arguments = arguments
        task.environment = ["HOME": NSHomeDirectory(), "PATH": "/usr/bin:/bin"]
        task.terminationHandler = { process in
            if process.terminationStatus != 0 {
                DispatchQueue.main.async {
                    let alert = NSAlert()
                    alert.messageText = "Agora command failed"
                    alert.informativeText = "Check the service with agora health and see ~/Library/Logs/Agora.log."
                    alert.runModal()
                }
            }
        }
        do { try task.run() } catch { NSApp.presentError(error) }
    }

    @objc private func openDashboard() {
        run(FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".local/bin/agora"), ["open"])
    }

    @objc private func restart() {
        let alert = NSAlert()
        alert.messageText = "Restart Agora?"
        alert.informativeText = "All connected agents will disconnect. Unfinished claims and reservations will need review."
        alert.addButton(withTitle: "Cancel")
        alert.addButton(withTitle: "Restart")
        NSApp.activate()
        if alert.runModal() == .alertSecondButtonReturn {
            run(URL(fileURLWithPath: "/bin/launchctl"), ["kickstart", "-k", service])
        }
    }
}
