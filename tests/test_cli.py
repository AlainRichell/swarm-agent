"""CLI-level tests for validate, render, catalog and serve errors."""

from __future__ import annotations

import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path

from swarm import cli
from swarm.render import render_envelope

ROOT = Path(__file__).resolve().parent.parent
DEMO_RUN = ROOT / ".swarm" / "runs" / "20261220-shop-admin"


def invoke(*args: str):
    stdout = io.StringIO()
    stderr = io.StringIO()
    with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
        code = cli.main(list(args))
    return code, stdout.getvalue(), stderr.getvalue()


class CliTests(unittest.TestCase):
    def test_validate_demo_envelope(self):
        code, out, err = invoke("validate", "envelope", str(DEMO_RUN / "envelope.json"))
        self.assertEqual(code, 0)
        self.assertEqual(err, "")
        self.assertIn("OK envelope: guided-feature, done, 2 summary item(s), 4 check(s), 1 artifact(s)", out)

    def test_validate_demo_tour(self):
        code, out, err = invoke("validate", "tour", str(DEMO_RUN / "tour.json"))
        self.assertEqual(code, 0)
        self.assertEqual(err, "")
        self.assertIn("OK tour: admin-access, 5 step(s)", out)

    def test_validate_invalid_envelope(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "envelope.json"
            path.write_text(
                json.dumps(
                    {
                        "version": "1",
                        "task": "change-flow",
                        "status": "done",
                        "title": "Broken",
                        "summary": ["No checks reported."],
                    }
                ),
                encoding="utf-8",
            )
            code, out, err = invoke("validate", "envelope", str(path))
        self.assertEqual(code, 1)
        self.assertEqual(out, "")
        self.assertIn("INVALID envelope", err)
        self.assertIn("requires at least one check", err)

    def test_render_demo_envelope(self):
        envelope_path = DEMO_RUN / "envelope.json"
        code, out, err = invoke("render", str(envelope_path))
        self.assertEqual(code, 0)
        self.assertEqual(err, "")
        expected = render_envelope(json.loads(envelope_path.read_text(encoding="utf-8")))
        self.assertEqual(out, expected)
        self.assertTrue(out.startswith("**Done — Catalog and admin access**\n"))
        self.assertIn("Tour: Admin access → tour.json", out)

    def test_render_invalid_envelope(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "envelope.json"
            path.write_text(
                json.dumps(
                    {
                        "version": "1",
                        "task": "guided-feature",
                        "status": "done",
                        "title": "Missing tour",
                        "summary": ["No tour."],
                        "checks": [{"name": "tests", "result": "pass"}],
                    }
                ),
                encoding="utf-8",
            )
            code, out, err = invoke("render", str(path))
        self.assertEqual(code, 1)
        self.assertEqual(out, "")
        self.assertIn("invalid envelope", err)
        self.assertIn("requires a 'tour' artifact", err)

    def test_catalog_list_and_show(self):
        code, out, err = invoke("catalog", "list")
        self.assertEqual(code, 0)
        self.assertEqual(err, "")
        for task_id in ("bootstrap-slice", "guided-feature", "change-flow"):
            self.assertIn(task_id, out)

        code, out, err = invoke("catalog", "show", "guided-feature")
        self.assertEqual(code, 0)
        self.assertEqual(err, "")
        self.assertIn("guided-feature — Guided feature", out)
        self.assertIn("Procedure:", out)
        self.assertIn("swarm tour check", out)
        self.assertIn("Presentation:", out)

    def test_catalog_show_unknown_task(self):
        code, out, err = invoke("catalog", "show", "missing-task")
        self.assertEqual(code, 1)
        self.assertEqual(out, "")
        self.assertIn("catalog error", err)

    def test_validate_tour_bad_start(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "tour.json"
            path.write_text(
                json.dumps(
                    {
                        "version": "1",
                        "id": "remote",
                        "title": "Remote",
                        "start": "https://example.com/",
                        "steps": [{"target": "#x", "hint": "X.", "expect": "click"}],
                    }
                ),
                encoding="utf-8",
            )
            code, out, err = invoke("validate", "tour", str(path))
        self.assertEqual(code, 1)
        self.assertEqual(out, "")
        self.assertIn("INVALID tour", err)
        self.assertIn("only proxies local apps", err)

    def test_serve_missing_tour(self):
        with tempfile.TemporaryDirectory() as directory:
            code, out, err = invoke("serve", "--tour", str(Path(directory) / "nope.json"))
        self.assertEqual(code, 1)
        self.assertEqual(out, "")
        self.assertIn("serve error", err)


if __name__ == "__main__":
    unittest.main()
