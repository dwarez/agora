import UserNotifications

@MainActor
final class Banners: NSObject, UNUserNotificationCenterDelegate {
    private let center = UNUserNotificationCenter.current()
    private var latest: Int64?
    private var pending = Set<String>()
    var select: ((String) -> Void)?

    func start() {
        center.delegate = self
        center.requestAuthorization(options: [.alert]) { _, error in
            if let error { NSLog("Agora notification permission: %@", error.localizedDescription) }
        }
    }

    func receive(_ inbox: Inbox) {
        let current = Set(inbox.threads.map(\.id))
        let cleared = Array(pending.subtracting(current))
        if !cleared.isEmpty { center.removeDeliveredNotifications(withIdentifiers: cleared) }
        pending = current
        let newest = inbox.threads.first?.latest ?? 0
        defer { latest = max(latest ?? 0, newest) }
        guard let latest else { return }
        for thread in inbox.threads where thread.latest > latest {
            let content = UNMutableNotificationContent()
            content.title = thread.count == 1 ? "New message" : "\(thread.count) pending messages"
            content.body = "Open the thread inbox in Agora."
            content.userInfo = ["thread": thread.id]
            let request = UNNotificationRequest(identifier: thread.id, content: content, trigger: nil)
            center.add(request) { error in
                if let error { NSLog("Agora notification: %@", error.localizedDescription) }
            }
        }
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter,
                                            willPresent notification: UNNotification) async -> UNNotificationPresentationOptions {
        [.banner, .list]
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter,
                                            didReceive response: UNNotificationResponse) async {
        guard response.actionIdentifier == UNNotificationDefaultActionIdentifier,
              let id = response.notification.request.content.userInfo["thread"] as? String else { return }
        await select?(id)
    }
}
