"""Preflight for the non-gating Pong report selector."""
from pathlib import Path
import runpy
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCOPE = runpy.run_path(str(ROOT / "scripts/select-pong-coverage.py"))
SELECT = SCOPE["select"]
REPORTS = set(SCOPE["REPORTS"])


class ReportScopeTest(unittest.TestCase):
    def test_fail_open_for_missing_parent_or_report_configuration_changes(self):
        self.assertEqual(SELECT(set()), REPORTS)
        self.assertEqual(SELECT({"scripts/select-pong-coverage.py"}), REPORTS)
        self.assertEqual(SELECT({".github/workflows/gameplay-tests.yml"}), REPORTS)

    def test_run_the_changed_backend_and_its_test_tools(self):
        self.assertEqual(SELECT({"experiments/raylib-rs/src/main.rs"}), {"raylib"})
        self.assertEqual(SELECT({"tests/coverage-raylib/window_probe.py"}), {"raylib"})
        self.assertEqual(SELECT({"experiments/sdl3/src/main.rs"}), {"sdl3"})
        shared_harness = SELECT({"tests/coverage-softbuffer/private_x11.py"})
        self.assertTrue({"softbuffer_linux", "raylib", "miniquad"} <= shared_harness)
        self.assertNotIn("canvas", shared_harness)

    def test_shared_code_invalidates_consuming_reports(self):
        timer_reports = SELECT({"crates/pong-benchmark/src/lib.rs"})
        self.assertTrue({"timer", "softbuffer_linux", "raylib", "sdl3"} <= timer_reports)
        self.assertNotIn("canvas", timer_reports)
        self.assertEqual(SELECT({"clients/web-wasm/pong.js"}), {"wasm_browser", "leptos"})
        self.assertIn("raylib", SELECT({"scenarios/smoke-v1.txt"}))

    def test_readme_change_does_not_repeat_native_reports(self):
        self.assertEqual(SELECT({"README.md"}), set())


if __name__ == "__main__":
    unittest.main()
