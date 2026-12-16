// Test fault *inputs* only, installed into a private simulator copy by the coverage harness.
import Foundation

enum PongReportFaultFixtures {
    private static let kind = ProcessInfo.processInfo.environment["PONG_TEST_FAILURE_FIXTURE"]
    static func resourceName(_ original: String) -> String {
        switch kind {
        case "fixture-missing": return "pong-coverage-fixture-deliberately-absent"
        case "player-winning-replay": return "coverage-winning-replay"
        default: return original
        }
    }

    static func outputRoot(_ original: URL) -> URL {
        guard kind == "output-parent-file" else { return original }
        guard let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first else {
            preconditionFailure("No simulator caches directory for test fixture")
        }
        let file = caches.appendingPathComponent("pong-coverage-parent-file-" + UUID().uuidString)
        do {
            try Data("coverage fixture".utf8).write(to: file, options: .withoutOverwriting)
        } catch {
            preconditionFailure("Cannot create coverage parent-file fixture: \(error)")
        }
        print("PONG_FAULT_FIXTURE_READY output-parent-file")
        return file
    }

    static func image<T>(_ actual: T?) -> T? {
        guard kind == "image-unavailable" else { return actual }
        precondition(actual != nil, "The renderer must return an image before the injected failure")
        print("PONG_FAULT_FIXTURE_READY image-unavailable")
        return nil
    }

    static func png(_ actual: Data?) -> Data? {
        guard kind == "png-unavailable" else { return actual }
        precondition(actual != nil, "The encoder must return PNG bytes before the injected failure")
        print("PONG_FAULT_FIXTURE_READY png-unavailable")
        return nil
    }

    static func prepareCapture(_ output: URL?) {
        guard kind == "capture-output-moved" else { return }
        guard let output, output.lastPathComponent.hasPrefix("replay-") else {
            preconditionFailure("Coverage fixture expects an owned replay directory")
        }
        let sibling = output.deletingLastPathComponent().appendingPathComponent(
            "pong-coverage-displaced-" + UUID().uuidString, isDirectory: true)
        do {
            try FileManager.default.moveItem(at: output, to: sibling)
        } catch {
            preconditionFailure("Cannot move owned replay directory for coverage fixture: \(error)")
        }
        print("PONG_FAULT_FIXTURE_READY capture-output-moved")
    }
}
