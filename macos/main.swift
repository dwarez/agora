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

    private let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    private let menu = NSMenu()
    private let feed = InboxFeed()
    private let banners = Banners()
    private let service = "gui/\(getuid())/local.agora.service"
    private var summary: Inbox?
    private var connecting = true
    private var requestedThread: String?

    func applicationDidFinishLaunching(_ notification: Notification) {
        guard let url = Bundle.main.url(forResource: "agora", withExtension: "svg"),
              let icon = NSImage(contentsOf: url) else {
            fatalError("Missing Agora menu icon")
        }
        icon.isTemplate = true
        icon.size = NSSize(width: 18, height: 18)
        item.button?.image = icon
        item.button?.imagePosition = .imageLeading
        item.button?.font = .monospacedDigitSystemFont(ofSize: 13, weight: .semibold)
        menu.delegate = self
        menu.autoenablesItems = false
        item.menu = menu
        display()
        banners.select = { [weak self] thread in self?.showInbox(thread) }
        banners.start()
        feed.update = { [weak self] inbox in
            guard let self else { return }
            connecting = false
            summary = inbox
            display()
            if let inbox {
                banners.receive(inbox)
                if let thread = requestedThread { showInbox(thread) }
            }
        }
        Task { await feed.watch() }
    }

    private var health: (String, NSColor) {
        if connecting { return ("Connecting to Agora…", .secondaryLabelColor) }
        guard summary != nil else { return ("Agora offline, retrying", .systemRed) }
        return ("Agora is running", .systemGreen)
    }

    private func display() {
        let count = summary?.count ?? 0
        let label = count == 1 ? "1 pending message" : "\(count) pending messages"
        var description = summary == nil ? health.0 : "\(health.0), \(label)"
        if let reason = summary?.blocked { description += "\nBudget: \(reason)" }
        item.button?.title = count > 0 ? " \(count)" : ""
        item.button?.toolTip = description
        item.button?.setAccessibilityLabel("Agora, \(description)")
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        let (title, color) = health
        let status = menu.addItem(withTitle: title, action: nil, keyEquivalent: "")
        status.attributedTitle = NSAttributedString(string: title, attributes: [
            .font: NSFont.systemFont(ofSize: 13, weight: .semibold), .foregroundColor: NSColor.labelColor
        ])
        status.image = NSImage(size: NSSize(width: 16, height: 16), flipped: false) { _ in
            color.setFill()
            NSBezierPath(ovalIn: NSRect(x: 3, y: 3, width: 10, height: 10)).fill()
            return true
        }
        status.isEnabled = false
        if let reason = summary?.blocked {
            let budget = menu.addItem(withTitle: "Budget: \(reason)", action: nil, keyEquivalent: "")
            budget.image = NSImage(systemSymbolName: "exclamationmark.triangle.fill", accessibilityDescription: "Budget blocked")?
                .withSymbolConfiguration(.init(paletteColors: [.systemYellow]))
            budget.isEnabled = false
        }
        menu.addItem(.separator())
        if let summary {
            if summary.threads.isEmpty {
                menu.addItem(withTitle: "No pending messages", action: nil, keyEquivalent: "").isEnabled = false
            } else {
                menu.addItem(.sectionHeader(title: "Pending messages"))
                for thread in summary.threads {
                    let row = action(thread.title, symbol: "envelope.fill", selector: #selector(selectThread(_:)))
                    row.representedObject = thread.id
                    row.badge = NSMenuItemBadge(count: thread.count)
                }
            }
            menu.addItem(.separator())
        }
        action("Open Dashboard", symbol: "arrow.up.right.square", selector: #selector(openDashboard)).isEnabled = summary != nil
        action("Restart Service…", symbol: "arrow.clockwise", selector: #selector(restart))
        menu.addItem(.separator())
        menu.addItem(withTitle: "Quit Menu Bar App", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
    }

    @discardableResult
    private func action(_ title: String, symbol: String, selector: Selector) -> NSMenuItem {
        let row = menu.addItem(withTitle: title, action: selector, keyEquivalent: "")
        row.target = self
        row.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
        return row
    }

    @objc private func selectThread(_ sender: NSMenuItem) {
        if let id = sender.representedObject as? String { showInbox(id) }
    }

    private func showInbox(_ thread: String) {
        guard let url = feed.dashboard(thread: thread) else {
            requestedThread = thread
            return
        }
        requestedThread = nil
        NSWorkspace.shared.open(url)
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
        if let url = feed.dashboard() { NSWorkspace.shared.open(url) }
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
