import XCTest

// Copied only into the private, uninstrumented Release simulator test project.
final class PongReleaseSmokeUITest: XCTestCase {
    func testReleaseIgnoresDebugReplayFlagAndUsesLiveGame() {
        let app = XCUIApplication()
        app.launchArguments = ["--scripted-test"]
        app.launch()
        let start = app.buttons["Start"]
        XCTAssertTrue(start.waitForExistence(timeout: 15))
        XCTAssertTrue(start.isEnabled)
        XCTAssertFalse(app.staticTexts["replay-status"].exists)
        start.tap()
        XCTAssertTrue(app.buttons["Restart"].exists)
        app.buttons["Pause"].tap()
        XCTAssertTrue(app.staticTexts["Paused"].exists)
        app.buttons["Resume"].tap()
        XCTAssertTrue(app.buttons["Pause"].exists)
        XCTAssertFalse(app.staticTexts["replay-status"].exists)
    }
}
