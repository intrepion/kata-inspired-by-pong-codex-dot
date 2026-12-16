from hashlib import sha256
from pathlib import Path

home = Path(__file__).parent
src = home / "experiments/native-swift/App"
manifest = {}
source_hashes = {}
EXPECTED = {'PongApp.swift': 'f5098ed647948cf05ddd0babe01bd42a52c6c1a0d6da12f17458bc35aab1b3b5', 'ScriptedDemo.swift': 'f5bfd7d46fcaf1177d619c15d4cf54a644a8fe8f07d7810c52e62e84530a4130'}
for filename, decision_map in {
    "PongApp.swift": {
        "replayGame": ("demo.replay?.game ?? game", 'pongReportOptional("app.replayGame", demo.replay?.game) ?? game'),
        "dragScripted": ("guard !scripted else { return }\n", 'guard pongReportBoolean("app.dragScripted", !scripted) else { return }\n'),
        "dragPlaying": ("playing: game.state == .playing", 'playing: pongReportBoolean("app.dragPlaying", game.state == .playing)'),
        "matchOver": ("displayedGame.state == .over ?", 'pongReportBoolean("app.matchOver", displayedGame.state == .over) ?'),
        "playerWon": ("displayedGame.scores[0] == 7 ?", 'pongReportBoolean("app.playerWon", displayedGame.scores[0] == 7) ?'),
        "pausedLabel": ('displayedGame.state == .paused ? "Paused"', 'pongReportBoolean("app.pausedLabel", displayedGame.state == .paused) ? "Paused"'),
        "statusScripted": ("if scripted { Text(demo.status)", 'if pongReportBoolean("app.statusScripted", scripted) { Text(demo.status)'),
        "startReady": ('game.state == .ready || game.state == .over ? "Start"', 'pongReportBoolean("app.startReady", game.state == .ready) || pongReportBoolean("app.startOver", game.state == .over) ? "Start"'),
        "resumeLabel": ('game.state == .paused ? "Resume"', 'pongReportBoolean("app.resumeLabel", game.state == .paused) ? "Resume"'),
        "pausePlaying": ("if game.state == .playing { touch.suppressActive()", 'if pongReportBoolean("app.pausePlaying", game.state == .playing) { touch.suppressActive()'),
        "pauseDisabledReady": (".disabled(game.state == .ready || game.state == .over)", '.disabled(pongReportBoolean("app.pauseDisabledReady", game.state == .ready) || pongReportBoolean("app.pauseDisabledOver", game.state == .over))'),
        "timerScripted": ("if scripted { demo.advance(); return }", 'if pongReportBoolean("app.timerScripted", scripted) { demo.advance(); return }'),
        "dragEnded": ("if !active { touch.end() }", 'if pongReportBoolean("app.dragEnded", !active) { touch.end() }'),
        "phaseScripted": ("guard !scripted else { return };", 'guard pongReportBoolean("app.phaseScripted", !scripted) else { return };'),
        "phaseInactive": ("if newPhase != .active {", 'if pongReportBoolean("app.phaseInactive", newPhase != .active) {'),
    },
    "ScriptedDemo.swift": {
        "enabled": ("guard enabled else", 'guard pongReportBoolean("demo.enabled", enabled) else'),
        "fixture": ('let fixture = Bundle.main.url(forResource: "smoke-v1", withExtension: "txt")', 'let fixture = pongReportOptional("demo.fixture", Bundle.main.url(forResource: "smoke-v1", withExtension: "txt"))'),
        "setupError": ('print("PONG_REPLAY_OUTPUT \\(output.path)")\n        } catch { status', 'print("PONG_REPLAY_OUTPUT \\(output.path)")\n            _ = pongReportBoolean("demo.setupError", false)\n        } catch { _ = pongReportBoolean("demo.setupError", true); status'),
        "current": ('guard let current = replay, !current.finished, !status.hasPrefix("Replay failed")', 'guard let current = pongReportOptional("demo.current", replay), pongReportBoolean("demo.currentRunning", !current.finished), pongReportBoolean("demo.statusOK", !status.hasPrefix("Replay failed"))'),
        "state": ("guard let state = replay else", 'guard let state = pongReportOptional("demo.state", replay) else'),
        "reportDue": ("if state.reportDue {", 'if pongReportBoolean("demo.reportDue", state.reportDue) {'),
        "captureDue": ("if state.captureDue {", 'if pongReportBoolean("demo.captureDue", state.captureDue) {'),
        "finished": ("if state.finished {", 'if pongReportBoolean("demo.finished", state.finished) {'),
        "advanceError": ('status = "Replay tick \\(replay!.tick)"\n        } catch { status', 'status = "Replay tick \\(replay!.tick)"\n            _ = pongReportBoolean("demo.advanceError", false)\n        } catch { _ = pongReportBoolean("demo.advanceError", true); status'),
        "render": ("let data = renderer.uiImage?.pngData()", 'let data = pongReportOptional("demo.png", pongReportOptional("demo.image", renderer.uiImage)?.pngData())'),
    },
}.items():
    path = src / filename
    original = path.read_text()
    source_hashes[filename] = sha256(path.read_bytes()).hexdigest()
    if source_hashes[filename] != EXPECTED[filename]:
        raise SystemExit(f"Review changed Swift app decisions: {filename}")
    s = original
    for _, (old, new) in decision_map.items():
        assert s.count(old) == 1, (filename, old)
        found = new.split('pongReport')
        line = original.index(old)
        for call in found[1:]:
            label = call.split('"')[1]
            assert label not in manifest or manifest[label]["original"] == old
            manifest[label] = {
                "file": filename, "line": original[:line].count("\n") + 1,
                "original": old,
            }
        s = s.replace(old, new)
    path.write_text(s)
import json
(home/"app-probe-manifest.json").write_text(json.dumps({"sources": source_hashes, "decisions": manifest},indent=2)+"\n")
print(f"{len(manifest)} selected app decisions for audit; not coverage evidence.")
