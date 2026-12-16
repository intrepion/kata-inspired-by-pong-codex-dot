import Foundation

private enum PongReportStorage {
    static let lock = NSLock()
    nonisolated(unsafe) static var seen: Set<String> = []
    static let trace = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)
        .first?.appendingPathComponent("pong-report-only-decisions.tsv")
}

func pongReportBoolean(_ key: String, _ value: Bool) -> Bool {
    let record = "\(key)\t\(value)\n"
    PongReportStorage.lock.lock()
    defer { PongReportStorage.lock.unlock() }
    guard !PongReportStorage.seen.contains(record), let url = PongReportStorage.trace else { return value }
    if !FileManager.default.fileExists(atPath: url.path) {
        _ = FileManager.default.createFile(atPath: url.path, contents: nil)
    }
    do {
        let file = try FileHandle(forWritingTo: url)
        defer { try? file.close() }
        try file.seekToEnd()
        try file.write(contentsOf: Data(record.utf8))
        PongReportStorage.seen.insert(record)
    } catch {
        // Probe failure does not alter the app. Missing evidence remains unobserved.
        print("PONG_DECISION_TRACE_FAILED \(error)")
    }
    return value
}

func pongReportOptional<T>(_ key: String, _ value: T?) -> T? {
    _ = pongReportBoolean(key, value != nil)
    return value
}
