import Foundation

struct Inbox: Decodable, Equatable {
    struct Thread: Decodable, Equatable {
        let id: String
        let title: String
        let count: Int
        let latest: Int64
    }

    let threads: [Thread]
    let blocked: String?
    var count: Int { threads.reduce(0) { $0 + $1.count } }
}

private final class LocalOnly: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask,
                    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
                    completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}

@MainActor
final class InboxFeed {
    private let session: URLSession
    private let origin = URL(string: "http://127.0.0.1:4747")!
    private var socket: URLSessionWebSocketTask?
    private var offline = false
    private var deadline: Timer?
    private var credential: String?
    private var last: Inbox?
    var update: ((Inbox?) -> Void)?

    init() {
        let config = URLSessionConfiguration.ephemeral
        config.connectionProxyDictionary = [:]
        config.timeoutIntervalForRequest = 5
        session = URLSession(configuration: config, delegate: LocalOnly(), delegateQueue: nil)
    }

    func dashboard(thread: String? = nil) -> URL? {
        guard let credential else { return nil }
        var url = URLComponents(url: origin, resolvingAgainstBaseURL: false)!
        var fragment = URLComponents()
        fragment.queryItems = [URLQueryItem(name: "token", value: credential)]
        if let thread { fragment.queryItems?.append(URLQueryItem(name: "inbox", value: thread)) }
        url.percentEncodedFragment = fragment.percentEncodedQuery
        return url.url
    }

    private func expire(after seconds: TimeInterval) {
        deadline?.invalidate()
        deadline = Timer.scheduledTimer(withTimeInterval: seconds, repeats: false) { [weak socket] _ in
            socket?.cancel(with: .goingAway, reason: nil)
        }
    }

    func watch() async {
        var address = URLComponents(url: origin, resolvingAgainstBaseURL: false)!
        address.scheme = "ws"
        address.path = "/ws"
        let file = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".agora/owner.token")
        while !Task.isCancelled {
            do {
                let token = try String(contentsOf: file, encoding: .utf8).trimmingCharacters(in: .whitespacesAndNewlines)
                let join = try JSONSerialization.data(withJSONObject: ["token": token, "inbox": true])
                let connection = session.webSocketTask(with: address.url!)
                socket = connection
                connection.resume()
                expire(after: 5)
                try await connection.send(.string(String(decoding: join, as: UTF8.self)))
                while case .string(let text) = try await connection.receive() {
                    let inbox = try JSONDecoder().decode(Inbox.self, from: Data(text.utf8))
                    expire(after: 25)
                    credential = token
                    offline = false
                    if last != inbox {
                        last = inbox
                        update?(inbox)
                    }
                }
            } catch {
                if !offline { NSLog("Agora inbox disconnected: %@", error.localizedDescription) }
            }
            deadline?.invalidate()
            socket?.cancel(with: .goingAway, reason: nil)
            socket = nil
            credential = nil
            last = nil
            if !offline { update?(nil) }
            offline = true
            try? await Task.sleep(for: .seconds(3))
        }
    }
}
