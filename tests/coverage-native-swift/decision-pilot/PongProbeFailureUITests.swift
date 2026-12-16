import XCTest

// Copied only into the private instrumented simulator test target.
final class PongProbeFailureUITests: XCTestCase {
    func testMissingPackagedFixtureHasVisibleFailure() {
        assertScriptedFailure("fixture-missing")
    }

    func testReplayOutputPathThatIsAFileHasVisibleFailure() {
        assertScriptedFailure("output-parent-file")
    }

    func testReplayCaptureWithUnavailableDirectoryHasVisibleFailure() {
        assertScriptedFailure("capture-output-moved")
    }

    func testRendererReturningNoImageHasVisibleRenderFailure() {
        assertScriptedFailure("image-unavailable", exact: "Replay failed: renderFailed")
    }

    func testPNGEncoderReturningNoDataHasVisibleRenderFailure() {
        assertScriptedFailure("png-unavailable", exact: "Replay failed: renderFailed")
    }

    func testScriptedDragAndBackgroundDoNotTakeOverReplay() {
        let app = XCUIApplication()
        app.launchArguments = ["--scripted-test"]
        app.launch()
        let status = app.staticTexts["replay-status"]
        XCTAssertTrue(status.waitForExistence(timeout: 15))
        let court = app.otherElements["pong-court"]
        XCTAssertTrue(court.waitForExistence(timeout: 10))
        let upper = court.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.2))
        let lower = court.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.9))
        upper.press(forDuration: 0.05, thenDragTo: lower)
        XCUIDevice.shared.press(.home)
        app.activate()
        let done = NSPredicate(format: "label == %@", "Replay complete: 1440 ticks, 6 PNG frames")
        expectation(for: done, evaluatedWith: status)
        waitForExpectations(timeout: 40)
        XCTAssertFalse(app.buttons["Start"].isEnabled)
    }

    private func assertScriptedFailure(_ fixture: String, exact: String? = nil, file: StaticString = #filePath, line: UInt = #line) {
        let app = XCUIApplication()
        app.launchArguments = ["--scripted-test"]
        app.launchEnvironment["PONG_TEST_FAILURE_FIXTURE"] = fixture
        app.launch()
        let status = app.staticTexts["replay-status"]
        XCTAssertTrue(status.waitForExistence(timeout: 15), file: file, line: line)
        let failed = exact.map { NSPredicate(format: "label == %@", $0) }
            ?? NSPredicate(format: "label BEGINSWITH %@", "Replay failed:")
        expectation(for: failed, evaluatedWith: status)
        waitForExpectations(timeout: 25)
        XCTAssertFalse(app.buttons["Start"].isEnabled, file: file, line: line)
    }
}
