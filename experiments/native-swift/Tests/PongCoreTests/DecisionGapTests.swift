import XCTest
@testable import PongCore

final class DecisionGapTests: XCTestCase {
    func testVerticalBallOnAPaddleFaceDoesNotBounceOrScore() {
        for x: Float in [52, 848] {
            var game = Game()
            game.start()
            game.serve = 0
            game.ball = Ball(x: x, y: 250, vx: 0, vy: 150)
            game.step(0.01, input: 0)
            XCTAssertEqual(game.ball.x, x)
            XCTAssertEqual(game.ball.y, 251.5, accuracy: 0.001)
            XCTAssertEqual(game.ball.vx, 0)
            XCTAssertEqual(game.ball.vy, 150)
            XCTAssertEqual(game.scores, [0, 0])
        }
    }

    func testUnknownProgrammaticReplayEventDoesNotStartTheMatch() {
        let manifest = ScenarioManifest(id: "unknown", seed: 42, hz: 120, end: 2, reportEvery: 1,
            events: [.init(tick: 0, action: "unknown"), .init(tick: 1, action: "start")],
            inputs: [], captures: [])
        var replay = ScenarioReplay(manifest)
        replay.step()
        XCTAssertEqual(replay.tick, 1)
        XCTAssertEqual(replay.game.state, .ready)
        replay.step()
        XCTAssertEqual(replay.tick, 2)
        XCTAssertEqual(replay.game.state, .playing)
    }

    func testMalformedAndMissingManifestTokensAreRejected() {
        let fields = "schema 1\nid Valid-Z9\nseed 42\nstep_hz 120\nend_tick 10\nreport_every 2"
        for input in [
            fields + "\nseed 7 extra",
            fields + "\ninput 1 2",
            fields.replacingOccurrences(of: "\nseed 42", with: ""),
            fields.replacingOccurrences(of: "Valid-Z9", with: "Valid{Z9"),
            fields.replacingOccurrences(of: "seed 42", with: "seed :"),
        ] {
            XCTAssertThrowsError(try ScenarioManifest.parse(input), input)
        }
        XCTAssertNoThrow(try ScenarioManifest.parse(fields))
    }

    func testFutureReplayInputStartsOnlyAtItsFirstTick() throws {
        let manifest = try ScenarioManifest.parse(
            "schema 1\nid delayed\nseed 42\nstep_hz 120\nend_tick 3\nreport_every 1\n"
            + "event 0 start\ninput 1 3 1")
        var replay = ScenarioReplay(manifest)
        replay.step()
        XCTAssertEqual(replay.game.player, 250, accuracy: 0.001)
        replay.step()
        XCTAssertGreaterThan(replay.game.player, 250)
    }
}
