"""Browser E2E checks for the demo tour: raw app and overlay player."""

from __future__ import annotations

import json
import os
import shutil
import sys
import tempfile
import threading
import unittest
from pathlib import Path

from demo.app import create_server
from swarm.browser_check import format_tour_check, run_tour_check
from swarm.player import make_player_server

ROOT = Path(__file__).resolve().parent.parent
TOUR_PATH = ROOT / ".swarm" / "runs" / "20261220-shop-admin" / "tour.json"
VARS_PATH = ROOT / "demo" / "check-vars.json"


def find_browser_for_test() -> str | None:
    candidates = [os.environ.get("SWARM_BROWSER", "")]
    if os.name == "nt":
        bases = [
            os.environ.get("ProgramFiles"),
            os.environ.get("ProgramFiles(x86)"),
            os.environ.get("LOCALAPPDATA"),
        ]
        for base in bases:
            if base:
                candidates.append(str(Path(base) / "Google" / "Chrome" / "Application" / "chrome.exe"))
                candidates.append(str(Path(base) / "Microsoft" / "Edge" / "Application" / "msedge.exe"))
    elif sys.platform == "darwin":
        candidates += [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ]
    else:
        candidates += [
            "/usr/bin/google-chrome",
            "/usr/bin/google-chrome-stable",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
            "/usr/bin/microsoft-edge",
        ]
    return next((candidate for candidate in candidates if candidate and Path(candidate).is_file()), None)


def node_available() -> bool:
    return bool(os.environ.get("SWARM_NODE") or shutil.which("node"))


@unittest.skipUnless(
    node_available() and find_browser_for_test(),
    "Node.js and Chrome/Edge are required for browser E2E tests",
)
class DemoTourE2ETests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.demo = create_server(port=0, db_path=Path(cls.tmp.name) / "shop.db", quiet=True)
        cls.demo_url = f"http://127.0.0.1:{cls.demo.server_address[1]}/"
        cls.demo_thread = threading.Thread(target=cls.demo.serve_forever, daemon=True)
        cls.demo_thread.start()

        tour_document = json.loads(TOUR_PATH.read_text(encoding="utf-8"))
        tour_document["start"] = cls.demo_url
        cls.tour_path = Path(cls.tmp.name) / "tour.json"
        cls.tour_path.write_text(json.dumps(tour_document), encoding="utf-8")

        cls.player = make_player_server(cls.tour_path, port=0, quiet=True)
        cls.player_url = cls.player.url
        cls.player_thread = threading.Thread(target=cls.player.serve_forever, daemon=True)
        cls.player_thread.start()

    @classmethod
    def tearDownClass(cls):
        for server in (cls.player, cls.demo):
            server.shutdown()
            server.server_close()
        cls.player_thread.join(timeout=5)
        cls.demo_thread.join(timeout=5)
        cls.tmp.cleanup()

    def test_tour_direct(self):
        result = run_tour_check(self.tour_path, vars_path=VARS_PATH)
        self.assertTrue(result.get("ok"), format_tour_check(result))
        self.assertEqual(result.get("mode"), "direct")
        self.assertEqual(result.get("steps_completed"), 5)
        self.assertTrue(format_tour_check(result).startswith("OK tour 'admin-access': 5/5 steps via direct"))

    def test_tour_through_player(self):
        result = run_tour_check(self.tour_path, vars_path=VARS_PATH, proxy_url=self.player_url)
        self.assertTrue(result.get("ok"), format_tour_check(result))
        self.assertEqual(result.get("mode"), "proxy")
        self.assertEqual(result.get("steps_completed"), 5)
        self.assertTrue(format_tour_check(result).startswith("OK tour 'admin-access': 5/5 steps via proxy"))


if __name__ == "__main__":
    unittest.main()
