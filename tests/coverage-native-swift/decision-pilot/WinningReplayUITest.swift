// Staging draft for the private simulator pilot's PongProbeFailureUITests file.
import XCTest

final class WinningReplayUITest: XCTestCase {
    func testScriptedPaddleInputCanWinAndShowPlayerVictory() {
        let app = XCUIApplication()
        app.launchArguments = ["--scripted-test"]
        app.launchEnvironment["PONG_TEST_FAILURE_FIXTURE"] = "player-winning-replay"
        app.launch()
        let status = app.staticTexts["replay-status"]
        XCTAssertTrue(status.waitForExistence(timeout: 15))
        // An odd last tick ends within a two-step update without losing its PNG.
        let finished = NSPredicate(format: "label == %@", "Replay complete: 3699 ticks, 6 PNG frames")
        expectation(for: finished, evaluatedWith: status)
        waitForExpectations(timeout: 80)
        XCTAssertTrue(app.staticTexts["You win!"].exists)
        XCTAssertTrue(app.staticTexts["7     :     0"].exists)
    }
}
