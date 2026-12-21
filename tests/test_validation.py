"""Unit tests for SWARM schemas, task rules, catalog and renderer."""

from __future__ import annotations

import copy
import json
import tempfile
import unittest
from pathlib import Path

from swarm import render, schema
from swarm.catalog import CatalogError, list_tasks, load_task
from swarm.validate import (
    validate_envelope_document,
    validate_envelope_file,
    validate_tour_document,
    validate_tour_file,
)

ROOT = Path(__file__).resolve().parent.parent
DEMO_RUN = ROOT / ".swarm" / "runs" / "20261220-shop-admin"


def base_tour() -> dict:
    return {
        "version": "1",
        "id": "demo-tour",
        "title": "Demo tour",
        "start": "http://127.0.0.1:8765/",
        "steps": [{"target": "#go", "hint": "Click Go.", "expect": "click"}],
    }


def base_envelope(**overrides) -> dict:
    document = {
        "version": "1",
        "task": "change-flow",
        "status": "done",
        "title": "Flow updated",
        "summary": ["Orders now reserve stock first."],
        "checks": [{"name": "tests", "result": "pass"}],
    }
    document.update(overrides)
    return document


class SchemaTests(unittest.TestCase):
    def test_unsupported_keyword_raises(self):
        with self.assertRaises(ValueError):
            schema.validate({}, {"type": "object", "oneOf": []})

    def test_multiple_types(self):
        self.assertEqual(schema.validate(None, {"type": ["object", "null"]}), [])
        self.assertEqual(schema.validate({}, {"type": ["object", "null"]}), [])
        self.assertTrue(schema.validate("x", {"type": ["object", "null"]}))

    def test_additional_properties(self):
        schema_doc = {
            "type": "object",
            "required": ["a"],
            "additionalProperties": False,
            "properties": {"a": {"type": "string", "minLength": 2}},
        }
        self.assertEqual(schema.validate({"a": "ok"}, schema_doc), [])
        errors = schema.validate({"a": "x", "b": 1}, schema_doc)
        self.assertTrue(any("at least 2" in error for error in errors))
        self.assertTrue(any("unknown field 'b'" in error for error in errors))


class TourValidationTests(unittest.TestCase):
    def test_base_tour_is_valid(self):
        self.assertEqual(validate_tour_document(base_tour()), [])

    def test_https_localhost_is_allowed(self):
        tour = base_tour()
        tour["start"] = "https://localhost:8443/app"
        self.assertEqual(validate_tour_document(tour), [])

    def test_non_local_host_is_rejected(self):
        tour = base_tour()
        tour["start"] = "https://example.com/"
        errors = validate_tour_document(tour)
        self.assertTrue(any("only proxies local apps" in error for error in errors))

    def test_credentials_in_start_are_rejected(self):
        tour = base_tour()
        tour["start"] = "http://user:pass@127.0.0.1:8765/"
        errors = validate_tour_document(tour)
        self.assertTrue(any("credentials" in error for error in errors))

    def test_reserved_player_path_is_rejected(self):
        tour = base_tour()
        tour["start"] = "http://127.0.0.1:8765/__swarm/health"
        errors = validate_tour_document(tour)
        self.assertTrue(any("/__swarm" in error for error in errors))

    def test_duplicate_step_ids(self):
        tour = base_tour()
        tour["steps"] = [
            {"id": "a", "target": "#a", "hint": "A.", "expect": "click"},
            {"id": "a", "target": "#b", "hint": "B.", "expect": "observe"},
        ]
        errors = validate_tour_document(tour)
        self.assertTrue(any("duplicate step id" in error for error in errors))

    def test_blank_hint_and_target(self):
        tour = base_tour()
        tour["steps"][0]["target"] = ""
        errors = validate_tour_document(tour)
        self.assertTrue(any("$.steps[0].target" in error for error in errors))

        tour = base_tour()
        tour["steps"][0]["hint"] = "   "
        errors = validate_tour_document(tour)
        self.assertTrue(any("$.steps[0].hint" in error for error in errors))

    def test_bad_expect_and_unknown_step_field(self):
        tour = base_tour()
        tour["steps"][0]["expect"] = "tap"
        tour["steps"][0]["selector"] = "#go"
        errors = validate_tour_document(tour)
        joined = "\n".join(errors)
        self.assertIn("must be one of", joined)
        self.assertIn("unknown field 'selector'", joined)

    def test_empty_steps(self):
        tour = base_tour()
        tour["steps"] = []
        errors = validate_tour_document(tour)
        self.assertTrue(any("at least 1 item" in error for error in errors))

    def test_tour_file_missing(self):
        errors = validate_tour_file(ROOT / "does-not-exist.json")
        self.assertTrue(errors and "file not found" in errors[0])


class EnvelopeValidationTests(unittest.TestCase):
    def test_demo_run_fixtures_are_valid(self):
        self.assertEqual(validate_envelope_file(DEMO_RUN / "envelope.json"), [])
        self.assertEqual(validate_tour_file(DEMO_RUN / "tour.json"), [])

    def test_base_envelope_is_valid(self):
        with tempfile.TemporaryDirectory() as directory:
            self.assertEqual(validate_envelope_document(base_envelope(), directory), [])

    def test_missing_required_field(self):
        document = base_envelope()
        del document["summary"]
        errors = validate_envelope_document(document, ".")
        self.assertTrue(any("missing required field 'summary'" in error for error in errors))

    def test_schema_limits(self):
        document = base_envelope(summary=["one", "two", "three", "four"])
        errors = validate_envelope_document(document, ".")
        self.assertTrue(any("$.summary: must have at most 3 item" in error for error in errors))

        document = base_envelope(title="x" * 61)
        errors = validate_envelope_document(document, ".")
        self.assertTrue(any("$.title" in error for error in errors))

        document = base_envelope(summary=["x" * 91])
        errors = validate_envelope_document(document, ".")
        self.assertTrue(any("$.summary[0]" in error for error in errors))

    def test_task_summary_limit_is_stricter_than_schema(self):
        document = {
            "version": "1",
            "task": "bootstrap-slice",
            "status": "needs_input",
            "title": "Shop",
            "summary": ["First fact.", "Second fact."],
            "question": {"text": "Where?", "choices": ["A", "B"]},
        }
        errors = validate_envelope_document(document, ".")
        self.assertTrue(any("task 'bootstrap-slice' allows at most 1" in error for error in errors))

    def test_change_flow_allows_two_bullets(self):
        document = base_envelope(summary=["First fact.", "Second fact."])
        self.assertEqual(validate_envelope_document(document, "."), [])

    def test_unknown_task(self):
        document = base_envelope(task="not-a-task")
        errors = validate_envelope_document(document, ".")
        self.assertTrue(any("unknown task" in error for error in errors))

    def test_status_not_allowed_by_task(self):
        document = base_envelope(task="bootstrap-slice", status="done")
        errors = validate_envelope_document(document, ".")
        self.assertTrue(any("allows needs_input; got 'done'" in error for error in errors))

    def test_bootstrap_slice_valid(self):
        document = {
            "version": "1",
            "task": "bootstrap-slice",
            "status": "needs_input",
            "title": "Shop",
            "summary": ["Ready for the first slice."],
            "question": {"text": "Where should we start?", "choices": ["Catalog", "Admin"]},
        }
        self.assertEqual(validate_envelope_document(document, "."), [])

    def test_needs_input_requires_question(self):
        document = {
            "version": "1",
            "task": "bootstrap-slice",
            "status": "needs_input",
            "title": "Shop",
            "summary": ["Ready."],
        }
        errors = validate_envelope_document(document, ".")
        self.assertTrue(any("requires a question" in error for error in errors))

    def test_question_choice_rules(self):
        document = {
            "version": "1",
            "task": "bootstrap-slice",
            "status": "needs_input",
            "title": "Shop",
            "summary": ["Ready."],
            "question": {"text": "Where?", "choices": ["Same", "Same"]},
        }
        errors = validate_envelope_document(document, ".")
        self.assertTrue(any("choices must be unique" in error for error in errors))

        document["question"]["choices"] = ["Only one"]
        errors = validate_envelope_document(document, ".")
        self.assertTrue(any("$.question.choices" in error for error in errors))

    def test_question_not_allowed_on_done(self):
        document = base_envelope(question={"text": "Where?", "choices": ["A", "B"]})
        errors = validate_envelope_document(document, ".")
        self.assertTrue(any("only allowed when status is needs_input" in error for error in errors))

    def test_done_requires_checks(self):
        document = base_envelope(checks=[])
        errors = validate_envelope_document(document, ".")
        self.assertTrue(any("requires at least one check" in error for error in errors))

    def test_done_requires_all_checks_passing(self):
        document = base_envelope(
            checks=[
                {"name": "tests", "result": "pass"},
                {"name": "lint", "result": "fail"},
            ]
        )
        errors = validate_envelope_document(document, ".")
        self.assertTrue(any("requires every check to pass" in error for error in errors))

    def test_blocked_can_report_failing_checks(self):
        document = base_envelope(
            status="blocked",
            checks=[{"name": "tests", "result": "fail", "detail": "2 failures"}],
            summary=["Blocked by failing unit tests."],
        )
        self.assertEqual(validate_envelope_document(document, "."), [])

    def test_guided_feature_requires_tour_artifact(self):
        document = base_envelope(
            task="guided-feature",
            title="Admin flow",
            summary=["Admin login works.", "Products can be managed."],
        )
        errors = validate_envelope_document(document, ".")
        self.assertTrue(any("requires a 'tour' artifact" in error for error in errors))

    def test_guided_feature_with_valid_tour(self):
        with tempfile.TemporaryDirectory() as directory:
            Path(directory, "tour.json").write_text(json.dumps(base_tour()), encoding="utf-8")
            document = base_envelope(
                task="guided-feature",
                title="Admin flow",
                summary=["Admin login works.", "Products can be managed."],
                artifacts=[{"type": "tour", "path": "tour.json", "label": "Admin"}],
            )
            self.assertEqual(validate_envelope_document(document, directory), [])

    def test_guided_feature_with_invalid_tour(self):
        with tempfile.TemporaryDirectory() as directory:
            bad = base_tour()
            bad["start"] = "https://example.com/"
            Path(directory, "tour.json").write_text(json.dumps(bad), encoding="utf-8")
            document = base_envelope(
                task="guided-feature",
                title="Admin flow",
                summary=["Admin login works."],
                artifacts=[{"type": "tour", "path": "tour.json"}],
            )
            errors = validate_envelope_document(document, directory)
            self.assertTrue(any("(tour tour.json): $.start" in error for error in errors))

    def test_missing_artifact_file(self):
        with tempfile.TemporaryDirectory() as directory:
            document = base_envelope(
                task="guided-feature",
                title="Admin flow",
                summary=["Admin login works."],
                artifacts=[{"type": "tour", "path": "missing.json"}],
            )
            errors = validate_envelope_document(document, directory)
            self.assertTrue(any("file not found" in error for error in errors))

    def test_artifact_cannot_escape_run_directory(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            outside = root / "outside.json"
            outside.write_text(json.dumps(base_tour()), encoding="utf-8")
            run_dir = root / "run"
            run_dir.mkdir()
            document = base_envelope(
                task="guided-feature",
                title="Admin flow",
                summary=["Admin login works."],
                artifacts=[{"type": "tour", "path": "../outside.json"}],
            )
            errors = validate_envelope_document(document, run_dir)
            self.assertTrue(any("must stay inside the run directory" in error for error in errors))

    def test_extra_envelope_fields_are_rejected(self):
        document = base_envelope(notes="free prose the renderer would not show")
        errors = validate_envelope_document(document, ".")
        self.assertTrue(any("unknown field 'notes'" in error for error in errors))


class RenderTests(unittest.TestCase):
    def test_done_render_exact(self):
        expected = (
            "**Done — Flow updated**\n"
            "\n"
            "- Orders now reserve stock first.\n"
            "\n"
            "Checks: 1/1 passed\n"
        )
        self.assertEqual(render.render_envelope(base_envelope()), expected)

    def test_blocked_render(self):
        document = base_envelope(
            status="blocked",
            summary=["Blocked by failing unit tests."],
            checks=[{"name": "tests", "result": "fail"}],
        )
        output = render.render_envelope(document)
        self.assertTrue(output.startswith("**Blocked — Flow updated**\n"))
        self.assertIn("Checks: 0/1 passed — not passing: tests", output)

    def test_needs_input_render_exact(self):
        document = {
            "version": "1",
            "task": "bootstrap-slice",
            "status": "needs_input",
            "title": "Shop",
            "summary": ["Ready for the first slice."],
            "question": {"text": "Where should we start?", "choices": ["Catalog", "Admin"]},
        }
        expected = (
            "**Shop**\n"
            "\n"
            "- Ready for the first slice.\n"
            "\n"
            "Where should we start?\n"
            "1. Catalog\n"
            "2. Admin\n"
            "\n"
            "Reply with a number.\n"
        )
        self.assertEqual(render.render_envelope(document), expected)

    def test_changed_count_and_artifacts(self):
        with tempfile.TemporaryDirectory() as directory:
            Path(directory, "tour.json").write_text(json.dumps(base_tour()), encoding="utf-8")
            document = base_envelope(
                task="guided-feature",
                title="Admin flow",
                summary=["Admin login works."],
                changes=[
                    {"path": "a.py", "what": "One"},
                    {"path": "b.py", "what": "Two"},
                ],
                artifacts=[{"type": "tour", "path": "tour.json", "label": "Admin access"}],
            )
            output = render.render_envelope(document)
            self.assertIn("Changed: 2 files", output)
            self.assertIn("Tour: Admin access → tour.json", output)
            self.assertNotIn("Reply with a number.", output)

        document = base_envelope(changes=[{"path": "src/orders.py", "what": "Reserve first"}])
        output = render.render_envelope(document)
        self.assertIn("Changed: 1 file (src/orders.py)", output)

    def test_render_demo_envelope(self):
        document = json.loads((DEMO_RUN / "envelope.json").read_text(encoding="utf-8"))
        output = render.render_envelope(document)
        lines = output.strip().splitlines()
        self.assertEqual(lines[0], "**Done — Catalog and admin access**")
        self.assertLessEqual(len(lines), 12)
        self.assertIn("Tour: Admin access → tour.json", output)


class CatalogTests(unittest.TestCase):
    def test_catalog_lists_expected_tasks(self):
        ids = {task.id for task in list_tasks()}
        self.assertEqual(ids, {"bootstrap-slice", "guided-feature", "change-flow"})

    def test_load_task_fields(self):
        task = load_task("guided-feature")
        self.assertEqual(task.allowed_statuses, ("done", "blocked"))
        self.assertTrue(task.require_checks)
        self.assertTrue(task.require_all_checks_pass)
        self.assertEqual(task.required_artifacts, ("tour",))
        self.assertEqual(task.summary_max, 3)

    def test_unknown_task_raises(self):
        with self.assertRaises(CatalogError):
            load_task("missing-task")

    def test_catalog_from_custom_directory(self):
        with tempfile.TemporaryDirectory() as directory:
            tasks = Path(directory) / "tasks"
            tasks.mkdir()
            tasks.joinpath("mini.toml").write_text(
                "\n".join(
                    [
                        'id = "mini"',
                        'title = "Mini task"',
                        'when = "Testing a custom catalog."',
                        'allowed_statuses = ["done"]',
                        "summary_max = 1",
                        "summary_item_max = 40",
                        "require_checks = false",
                        "procedure = [\"Do the thing.\"]",
                    ]
                ),
                encoding="utf-8",
            )
            task = load_task("mini", catalog_dir=directory)
            self.assertEqual(task.title, "Mini task")
            document = {
                "version": "1",
                "task": "mini",
                "status": "done",
                "title": "Thing",
                "summary": ["Done."],
            }
            self.assertEqual(validate_envelope_document(document, ".", catalog_dir=directory), [])

    def test_catalog_id_must_match_filename(self):
        with tempfile.TemporaryDirectory() as directory:
            tasks = Path(directory) / "tasks"
            tasks.mkdir()
            tasks.joinpath("one.toml").write_text(
                'id = "two"\ntitle = "T"\nwhen = "W"\nallowed_statuses = ["done"]\nprocedure = ["X."]\n',
                encoding="utf-8",
            )
            with self.assertRaises(CatalogError):
                load_task("one", catalog_dir=directory)


if __name__ == "__main__":
    unittest.main()
