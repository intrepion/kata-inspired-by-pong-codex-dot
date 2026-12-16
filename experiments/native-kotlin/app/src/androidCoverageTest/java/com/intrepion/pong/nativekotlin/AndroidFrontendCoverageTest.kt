package com.intrepion.pong.nativekotlin

import android.content.ContextWrapper
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.view.InputDevice
import android.view.MotionEvent
import android.view.View
import android.view.WindowInsets
import android.widget.Button
import android.widget.LinearLayout
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.annotation.LooperMode
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadows.ShadowLegacyBitmap
import java.io.IOException
import java.io.OutputStream
import java.io.File

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@LooperMode(LooperMode.Mode.PAUSED)
class AndroidFrontendCoverageTest {
    @Test
    fun replayIgnoresAnUnknownProgrammaticEventAndContinues() {
        // Parsing rejects unknown actions, but callers can construct a manifest.
        val manifest = ScenarioManifest("programmatic", 1uL, 60, 3, 1,
            listOf(ScenarioEvent(0, "unknown"), ScenarioEvent(1, "start")),
            emptyList(), emptyList())
        val replay = ScenarioReplay(manifest)
        replay.step()
        assertEquals(1L, replay.tick)
        assertEquals(GameState.READY, replay.game.state)
        replay.step()
        assertEquals(2L, replay.tick)
        assertEquals(GameState.PLAYING, replay.game.state)
    }

    @Test
    fun normalActivityButtonsPauseAndResumeAndInsets() {
        for ((requested, debug) in listOf(false to true, true to false)) {
            val app = RuntimeEnvironment.getApplication()
            val oldFlags = app.applicationInfo.flags
            if (debug) app.applicationInfo.flags = oldFlags or ApplicationInfo.FLAG_DEBUGGABLE
            else app.applicationInfo.flags = oldFlags and ApplicationInfo.FLAG_DEBUGGABLE.inv()
            try {
                val controller = Robolectric.buildActivity(MainActivity::class.java, Intent().putExtra("pong_scripted", requested))
                val activity = controller.setup().get()
                val column = requireNotNull(activity.findViewById<android.view.ViewGroup>(android.R.id.content)).getChildAt(0) as LinearLayout
                val view = column.getChildAt(1) as PongView
                val buttons = column.getChildAt(2) as LinearLayout
                val start = buttons.getChildAt(0) as Button
                val pause = buttons.getChildAt(1) as Button
                assertFalse(view.scripted)
                assertTrue(start.isEnabled && pause.isEnabled)
                assertTrue(start.performClick())
                assertEquals(GameState.PLAYING, view.game.state)
                assertTrue(pause.performClick())
                assertEquals(GameState.PAUSED, view.game.state)
                assertTrue(pause.performClick())
                assertEquals(GameState.PLAYING, view.game.state)
                column.dispatchApplyWindowInsets(WindowInsets.Builder().setSystemWindowInsets(android.graphics.Insets.of(0, 12, 0, 34)).build())
                assertEquals(28, column.paddingTop)
                assertEquals(50, column.paddingBottom)
                view.touch.down(3, 220f)
                controller.pause()
                assertEquals(GameState.PAUSED, view.game.state)
                assertNull(view.touch.targetY)
                assertFalse(view.active)
                controller.resume()
                assertTrue(view.active)
                assertEquals(0L, view.last)
                controller.pause().stop().destroy()
            } finally {
                app.applicationInfo.flags = oldFlags
            }
        }
    }

    @Test
    fun debugReplayDisablesManualInputAndInactiveViewDoesNotAdvance() {
        val app = RuntimeEnvironment.getApplication()
        val flags = app.applicationInfo.flags
        app.applicationInfo.flags = flags or ApplicationInfo.FLAG_DEBUGGABLE
        try {
            val controller = Robolectric.buildActivity(MainActivity::class.java, Intent().putExtra("pong_scripted", true))
            val activity = controller.setup().get()
            val column = requireNotNull(activity.findViewById<android.view.ViewGroup>(android.R.id.content)).getChildAt(0) as LinearLayout
            val view = column.getChildAt(1) as PongView
            val buttons = column.getChildAt(2) as LinearLayout
            assertTrue(view.scripted)
            assertFalse(buttons.getChildAt(0).isEnabled)
            assertFalse(buttons.getChildAt(1).isEnabled)
            assertTrue(send(view, MotionEvent.ACTION_DOWN, 0, 0 to 270f))
            assertNull(view.touch.targetY)
            view.layout(0, 0, 300, 280)
            val bitmap = Bitmap.createBitmap(300, 280, Bitmap.Config.ARGB_8888)
            try {
                view.draw(Canvas(bitmap))
                assertEquals(GameState.PLAYING, view.game.state)
                controller.pause()
                assertFalse(view.active)
                val position = view.game.player
                repeat(10) { view.draw(Canvas(bitmap)) }
                assertEquals(GameState.PLAYING, view.game.state)
                assertEquals(position, view.game.player, 0f)
                controller.resume().pause().stop().destroy()
            } finally {
                bitmap.recycle()
            }
        } finally {
            app.applicationInfo.flags = flags
        }
    }

    @Test
    fun multiPointerDragAndReleasedClickHandlersUseViewCoordinates() {
        val view = PongView(RuntimeEnvironment.getApplication())
        view.layout(0, 0, 900, 640)
        val bitmap = Bitmap.createBitmap(900, 640, Bitmap.Config.ARGB_8888)
        try {
            view.draw(Canvas(bitmap))
            assertNotEquals(Color.BLACK, bitmap.getPixel(140, 220))
            assertTrue(send(view, MotionEvent.ACTION_MOVE, 0, 7 to 220f))
            assertNull(view.touch.pointerId)
            assertTrue(send(view, MotionEvent.ACTION_DOWN, 0, 0 to 230f))
            assertEquals(0, view.touch.pointerId)
            assertTrue(send(view, MotionEvent.ACTION_POINTER_DOWN, 1, 0 to 230f, 1 to 280f))
            assertTrue(send(view, MotionEvent.ACTION_MOVE, 0, 0 to 340f, 1 to 280f))
            assertNotNull(view.touch.targetY)
            view.game.start()
            val before = view.game.player
            view.last = System.nanoTime() - 30_000_000L
            view.draw(Canvas(bitmap))
            assertNotEquals(before, view.game.player)
            assertTrue(send(view, MotionEvent.ACTION_POINTER_UP, 1, 0 to 340f, 1 to 280f))
            assertEquals(0, view.touch.pointerId)
            assertTrue(send(view, MotionEvent.ACTION_MOVE, 0, 7 to 230f))
            assertNull(view.touch.pointerId)
            assertTrue(send(view, MotionEvent.ACTION_DOWN, 0, 0 to 230f))
            assertTrue(send(view, MotionEvent.ACTION_CANCEL, 0, 0 to 230f))
            assertNull(view.touch.targetY)
            assertTrue(send(view, MotionEvent.ACTION_DOWN, 0, 0 to 230f))
            assertTrue(send(view, MotionEvent.ACTION_UP, 0, 0 to 230f))
            assertNull(view.touch.targetY)
            assertTrue(send(view, MotionEvent.ACTION_HOVER_MOVE, 0, 0 to 230f))
            for ((status, score) in listOf(GameState.PAUSED to 0, GameState.OVER to 7, GameState.OVER to 2)) {
                view.game.state = status
                view.game.scores[0] = score
                view.draw(Canvas(bitmap))
                assertNotEquals(Color.BLACK, bitmap.getPixel(140, 220))
            }
        } finally {
            bitmap.recycle()
        }
    }

    @Test
    fun replayWritesSixRealPngsAndCompletionOnlyOnce() {
        val app = RuntimeEnvironment.getApplication()
        val root = File(app.filesDir, "replays")
        val before = root.listFiles().orEmpty().toSet()
        val replay = AndroidReplay(app)
        val dir = (root.listFiles().orEmpty().toSet() - before).single()
        var draws = 0
        val render: (Canvas) -> Unit = { canvas ->
            draws += 1
            canvas.drawColor(Color.MAGENTA)
        }
        replay.capture(0, 12, render)
        replay.capture(12, 0, render)
        assertEquals(0, draws)
        while (!replay.scenario.finished) {
            replay.advance()
            replay.capture(32, 24, render)
            replay.capture(32, 24, render)
        }
        replay.advance()
        replay.capture(32, 24, render)
        val pngs = dir.listFiles().orEmpty().filter { it.extension == "png" }.sortedBy { it.name }
        assertEquals(listOf("0120", "0240", "0480", "0600", "1320", "1440").map { "tick-$it.png" }, pngs.map { it.name })
        assertEquals(6, draws)
        val first = android.graphics.BitmapFactory.decodeFile(pngs.first().path)
        assertNotNull(first)
        assertEquals(32, first.width)
        assertEquals(24, first.height)
        assertEquals(Color.MAGENTA, first.getPixel(2, 2))
        first.recycle()
        val records = File(dir, "telemetry.jsonl").readLines().map(::JSONObject)
        assertEquals(13, records.size)
        assertTrue(records.last().getBoolean("finished"))
        val done = JSONObject(File(dir, "complete.json").readText())
        assertEquals(1440, done.getInt("tick"))
        assertEquals(6, done.getInt("captureCount"))
    }

    @Test
    fun theReplayViewStopsAdvancingOnlyAfterWritingItsFinalFrame() {
        val app = RuntimeEnvironment.getApplication()
        val root = File(app.filesDir, "replays")
        val prior = root.listFiles().orEmpty().toSet()
        val view = PongView(app, scripted = true)
        val dir = (root.listFiles().orEmpty().toSet() - prior).single()
        view.layout(0, 0, 220, 210)
        val bitmap = Bitmap.createBitmap(220, 210, Bitmap.Config.ARGB_8888)
        try {
            val canvas = Canvas(bitmap)
            repeat(1440) { view.draw(canvas) }
            val complete = File(dir, "complete.json")
            val before = complete.readText()
            assertEquals(6, JSONObject(before).getInt("captureCount"))
            val telemetry = File(dir, "telemetry.jsonl").readText()
            repeat(3) { view.draw(canvas) }
            assertEquals(before, complete.readText())
            assertEquals(telemetry, File(dir, "telemetry.jsonl").readText())
        } finally {
            bitmap.recycle()
        }
    }

    @Test
    fun replayRejectsAnAppFilesLocationThatIsNotADirectory() {
        val app = RuntimeEnvironment.getApplication()
        val file = File.createTempFile("not-a-directory-", ".tmp", app.filesDir)
        val context = object : ContextWrapper(app) {
            override fun getFilesDir(): File = file
        }
        assertThrows(IllegalStateException::class.java) { AndroidReplay(context) }
        assertTrue(file.isFile)
    }

    @Test
    @Config(shadows = [RejectPngBitmap::class])
    @GraphicsMode(GraphicsMode.Mode.LEGACY)
    fun replayRejectsAReportedEncoderFailure() {
        val app = RuntimeEnvironment.getApplication()
        val root = File(app.filesDir, "replays")
        val prior = root.listFiles().orEmpty().toSet()
        val replay = AndroidReplay(app)
        val dir = (root.listFiles().orEmpty().toSet() - prior).single()
        repeat(120) { replay.advance() }
        assertThrows(IllegalStateException::class.java) {
            replay.capture(32, 24) { it.drawColor(Color.MAGENTA) }
        }
        assertEquals(0L, File(dir, "tick-0120.png").length())
        assertFalse(File(dir, "complete.json").exists())
    }

    @Test
    fun aReplayCompletionReportsAnAppOwnedStorageFailureWithoutLosingTheFrames() {
        val app = RuntimeEnvironment.getApplication()
        val root = File(app.filesDir, "replays")
        val prior = root.listFiles().orEmpty().toSet()
        val replay = AndroidReplay(app)
        val dir = (root.listFiles().orEmpty().toSet() - prior).single()
        val render: (Canvas) -> Unit = { it.drawColor(Color.MAGENTA) }
        repeat(1439) {
            replay.advance()
            replay.capture(32, 24, render)
        }
        val completion = File(dir, "complete.json")
        assertTrue(completion.mkdir())
        replay.advance()
        assertTrue(replay.scenario.finished)
        assertThrows(IOException::class.java) { replay.capture(32, 24, render) }
        assertTrue(File(dir, "tick-1440.png").length() > 0)
        val moved = File(root, dir.name + "-saved")
        assertTrue(dir.renameTo(moved))
        assertTrue(dir.createNewFile())
        assertThrows(IOException::class.java) { replay.capture(32, 24, render) }
        assertEquals(6, moved.listFiles().orEmpty().count { it.extension == "png" })
        assertTrue(File(moved, "telemetry.jsonl").isFile)
    }

    private fun send(view: View, action: Int, index: Int, vararg points: Pair<Int, Float>): Boolean {
        val properties = points.map { point -> MotionEvent.PointerProperties().apply {
            id = point.first
            toolType = MotionEvent.TOOL_TYPE_FINGER
        } }.toTypedArray()
        val coordinates = points.map { point -> MotionEvent.PointerCoords().apply {
            x = 64f
            y = point.second
            pressure = 1f
            size = 1f
        } }.toTypedArray()
        val event = MotionEvent.obtain(1L, 2L, action or (index shl MotionEvent.ACTION_POINTER_INDEX_SHIFT),
            points.size, properties, coordinates, 0, 0, 1f, 1f, 0, 0, InputDevice.SOURCE_TOUCHSCREEN, 0)
        return try { view.onTouchEvent(event) } finally { event.recycle() }
    }
}

/** Simulate the encoder's documented false return without touching the real filesystem beyond the test app directory. */
@Implements(Bitmap::class)
class RejectPngBitmap : ShadowLegacyBitmap() {
    @Implementation
    override fun compress(format: Bitmap.CompressFormat, quality: Int, stream: OutputStream): Boolean = false
}
