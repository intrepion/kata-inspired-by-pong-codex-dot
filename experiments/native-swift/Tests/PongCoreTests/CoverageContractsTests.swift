import XCTest
@testable import PongCore

final class CoverageContractsTests: XCTestCase {
    func testTopWallReflectionBeforeAndAfterPaddleContact() {
        for (x, vx): (Float, Float) in [(60, -350), (840, 350)] {
            var before = Game()
            before.start()
            before.serve = 0
            before.player = 455
            before.cpu = 455
            before.ball = Ball(x: x, y: 490, vx: vx, vy: 600)
            before.step(0.033, input: 0)
            XCTAssertLessThan(before.ball.vx * vx, 0)
            XCTAssertLessThanOrEqual(before.ball.y, 492)
            var after = Game()
            after.start()
            after.serve = 0
            after.player = 455
            after.cpu = 455
            after.ball = Ball(x: x == 60 ? 54 : 846, y: 491.7, vx: vx, vy: 0)
            after.step(1 / 120, input: 0)
            XCTAssertLessThan(after.ball.vx * vx, 0)
            XCTAssertLessThan(after.ball.vy, 0)
            XCTAssertLessThanOrEqual(after.ball.y, 492)
        }
    }

    func testInvalidSimulationSamplesAndUnstartedPauseLeaveStateUnchanged() {
        var game = Game()
        game.togglePause()
        XCTAssertEqual(game.state, .ready)
        game.pause()
        XCTAssertEqual(game.state, .ready)
        game.start()
        let before = (game.player, game.cpu, game.ball.x, game.serve)
        for value in [Float.nan, .infinity, -.infinity] {
            game.step(0.033, input: value)
            game.step(value, input: 1)
            XCTAssertEqual(game.player, before.0)
            XCTAssertEqual(game.cpu, before.1)
            XCTAssertEqual(game.ball.x, before.2)
            XCTAssertEqual(game.serve, before.3)
        }
        game.togglePause()
        XCTAssertEqual(game.state, .paused)
        game.togglePause()
        XCTAssertEqual(game.state, .playing)
    }

    func testManifestValidationRejectsMalformedNumbersOrderingAndBounds() {
        let fields = """
        schema 1
        id Case-19
        seed 42
        step_hz 120
        end_tick 10
        report_every 2
        """
        for bad in [
            fields.replacingOccurrences(of: "Case-19", with: "Case_19"),
            fields.replacingOccurrences(of: "seed 42", with: "seed -1"),
            fields.replacingOccurrences(of: "seed 42", with: "seed 4294967296"),
            fields.replacingOccurrences(of: "schema 1", with: "schema 2"),
            fields.replacingOccurrences(of: "end_tick 10", with: "end_tick 0"),
            fields.replacingOccurrences(of: "report_every 2", with: "report_every 0"),
            fields + "\nunknown 1",
            fields + "\nevent 10 start",
            fields + "\nevent 0 start\nevent 0 pause",
            fields + "\nevent 1",
            fields + "\ninput 3 3 0",
            fields + "\ninput 0 2 9",
            fields + "\ninput 0 11 1",
            fields + "\ninput 0 4 1\ninput 2 5 -1",
            fields + "\ncapture 2 4",
            fields + "\ncapture 0",
            fields + "\ncapture 11",
            fields + "\ncapture 4\ncapture 3",
        ] {
            XCTAssertThrowsError(try ScenarioManifest.parse(bad), bad)
        }
        XCTAssertNoThrow(try ScenarioManifest.parse(fields + """

        event 0 start
        event 8 pause
        input 0 2 1
        input 2 10 -1
        capture 1
        capture 10
        """))
    }
}
