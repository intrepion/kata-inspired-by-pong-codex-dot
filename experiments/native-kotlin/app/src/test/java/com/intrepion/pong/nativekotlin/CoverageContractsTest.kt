package com.intrepion.pong.nativekotlin

import org.junit.Assert.*
import org.junit.Test

class CoverageContractsTest {
    private val fields = """
        schema 1
        id round-42
        seed 42
        step_hz 120
        end_tick 10
        report_every 2
    """.trimIndent()

    @Test fun malformedSyntaxAndOutOfRangeNumbers() {
        val malformed = listOf(
            fields.replace("schema 1", "schema 2"),
            fields.replace("schema 1\n", ""),
            fields.replace("round-42", "round_42"),
            fields.replace("seed 42", "seed -1"),
            fields.replace("seed 42", "seed 4294967296"),
            fields + "\nunknown 6",
            fields + "\nunknown",
            fields + "\nevent 0",
            fields + "\nevent 0 finish",
            fields + "\ninput 0 2",
            fields + "\ninput 0 2 9",
            fields + "\ncapture 2 4",
        )
        for (text in malformed) assertThrows(text, IllegalArgumentException::class.java) {
            ScenarioManifest.parse(text)
        }
    }

    @Test fun unrecognizedKeywordsAreRejectedEvenWithMatchingHashes() {
        for ((real, replacement, args) in listOf(
            Triple("event", "fWent", "0 start"),
            Triple("input", "jOput", "0 2 1"),
            Triple("capture", "dBpture", "1"),
        )) {
            assertNotEquals(real, replacement)
            assertEquals(real.hashCode(), replacement.hashCode())
            assertThrows(IllegalArgumentException::class.java) {
                ScenarioManifest.parse(fields + "\n" + replacement + " " + args)
            }
        }
    }

    @Test fun replayRangesAndOrderingAreValidated() {
        val malformed = listOf(
            fields.replace("step_hz 120", "step_hz 0"),
            fields.replace("end_tick 10", "end_tick 0"),
            fields.replace("report_every 2", "report_every 0"),
            fields + "\nevent 10 start",
            fields + "\nevent 3 start\nevent 2 pause",
            fields + "\nevent 3 start\nevent 3 pause",
            fields + "\ninput 3 3 0",
            fields + "\ninput 0 11 1",
            fields + "\ninput 0 5 1\ninput 3 7 -1",
            fields + "\ncapture 0",
            fields + "\ncapture 11",
            fields + "\ncapture 4\ncapture 3",
            fields + "\ncapture 4\ncapture 4",
        )
        for (text in malformed) assertThrows(text, IllegalArgumentException::class.java) {
            ScenarioManifest.parse(text)
        }

        val empty = ScenarioManifest.parse(fields)
        assertTrue(empty.events.isEmpty())
        assertTrue(empty.inputs.isEmpty())
        assertTrue(empty.captures.isEmpty())
        val replay = ScenarioReplay(
            ScenarioManifest.parse(fields + """
                |
                |event 0 start
                |event 5 pause
                |event 6 toggle_pause
                |input 2 3 1
                |input 3 4 -1
                |capture 1
                |capture 10
            """.trimMargin().let { "\n" + it.trim() })
        )
        replay.step()
        assertEquals(250f, replay.game.player, 0f)
        assertTrue(replay.captureDue)
        replay.step()
        assertEquals(250f, replay.game.player, 0f)
        replay.step()
        assertTrue(replay.game.player > 250f)
        replay.step()
        assertEquals(250f, replay.game.player, 0.001f)
        while (!replay.finished) replay.step()
        assertTrue(replay.captureDue)
        assertEquals(GameState.PLAYING, replay.game.state)
    }

    @Test fun upperWallReflectionBeforeAndAfterPaddleContact() {
        for ((x, vx) in listOf(60f to -350f, 840f to 350f)) {
            fun nearUpperWall() = Game().apply {
                start()
                serve = 0f
                player = 455f
                cpu = 455f
            }
            val before = nearUpperWall()
            before.ball = Ball(x, 490f, vx, 600f)
            before.step(.033f, 0f)
            assertTrue(before.ball.vx * vx < 0f)
            assertTrue(before.ball.y <= 492f)
            val after = nearUpperWall()
            after.ball = Ball(if (x == 60f) 54f else 846f, 491.7f, vx, 0f)
            after.step(1f / 120, 0f)
            assertTrue(after.ball.vx * vx < 0f)
            assertTrue(after.ball.vy < 0f)
            assertTrue(after.ball.y <= 492f)
        }
    }

    @Test fun stationaryBallAtPaddleFaceAndInvalidInputDoNotAdvance() {
        val game = Game()
        game.pause()
        game.togglePause()
        assertEquals(GameState.READY, game.state)
        game.start()
        game.serve = 0f
        game.ball = Ball(52f, 250f, 0f, 0f)
        val before = game.ball.copy()
        for (invalid in listOf(Float.NaN, Float.POSITIVE_INFINITY, Float.NEGATIVE_INFINITY)) {
            game.step(.033f, invalid)
            assertEquals(250f, game.player, 0f)
            assertEquals(before, game.ball)
        }
        game.step(.033f, 0f)
        assertEquals(before, game.ball)
        assertArrayEquals(intArrayOf(0,0), game.scores)
    }
}
