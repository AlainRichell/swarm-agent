"""Envelope and tour validation: JSON Schema files plus task-specific rules."""

from __future__ import annotations

import json
from functools import lru_cache
from pathlib import Path
from urllib.parse import urlsplit

from . import schema
from .catalog import CatalogError, load_task

ROOT = Path(__file__).resolve().parent.parent
SCHEMA_DIR = ROOT / "schema"
ENVELOPE_SCHEMA = "envelope.v1.schema.json"
TOUR_SCHEMA = "tour.v1.schema.json"
LOCAL_HOSTS = {"localhost", "127.0.0.1", "::1"}


@lru_cache(maxsize=8)
def _load_schema(name: str) -> dict:
    return json.loads((SCHEMA_DIR / name).read_text(encoding="utf-8"))


def read_json_file(path: str | Path) -> dict:
    file_path = Path(path)
    if not file_path.is_file():
        raise ValueError(f"file not found: {file_path}")
    try:
        document = json.loads(file_path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise ValueError(f"{file_path}: invalid JSON: {exc}") from exc
    except UnicodeDecodeError as exc:
        raise ValueError(f"{file_path}: not valid UTF-8: {exc}") from exc
    if not isinstance(document, dict):
        raise ValueError(f"{file_path}: top-level value must be an object")
    return document


def validate_tour_document(document: dict) -> list[str]:
    errors = schema.validate(document, _load_schema(TOUR_SCHEMA))
    if errors:
        return errors

    try:
        parsed = urlsplit(document["start"])
        host = (parsed.hostname or "").lower()
    except ValueError as exc:
        return [f"$.start: invalid URL: {exc}"]

    if host not in LOCAL_HOSTS:
        errors.append(
            "$.start: the SWARM player only proxies local apps "
            f"(localhost, 127.0.0.1, ::1); got {host or document['start']!r}"
        )
    if parsed.username or parsed.password:
        errors.append("$.start: credentials in the URL are not allowed")
    if parsed.path.startswith("/__swarm"):
        errors.append("$.start: paths under /__swarm are reserved for the player")

    seen_ids: set[str] = set()
    for index, step in enumerate(document["steps"]):
        if not step["target"].strip():
            errors.append(f"$.steps[{index}].target: must not be blank")
        if not step["hint"].strip():
            errors.append(f"$.steps[{index}].hint: must not be blank")
        step_id = step.get("id")
        if step_id is not None:
            if step_id in seen_ids:
                errors.append(f"$.steps[{index}].id: duplicate step id {step_id!r}")
            seen_ids.add(step_id)
    return errors


def validate_tour_file(path: str | Path) -> list[str]:
    try:
        document = read_json_file(path)
    except ValueError as exc:
        return [str(exc)]
    return validate_tour_document(document)


def load_valid_tour(path: str | Path) -> dict:
    document = read_json_file(path)
    errors = validate_tour_document(document)
    if errors:
        raise ValueError(f"{path}: invalid tour:\n- " + "\n- ".join(errors))
    return document


def _artifact_errors(base_dir: Path, artifact: dict, index: int) -> list[str]:
    errors: list[str] = []
    relative = artifact["path"]
    base = base_dir.resolve()
    candidate = (base / relative).resolve()
    try:
        candidate.relative_to(base)
    except ValueError:
        return [f"$.artifacts[{index}].path: must stay inside the run directory ({base})"]

    if not candidate.is_file():
        return [f"$.artifacts[{index}].path: file not found: {candidate}"]

    if artifact["type"] == "tour":
        try:
            tour_document = read_json_file(candidate)
        except ValueError as exc:
            return [f"$.artifacts[{index}] (tour {relative}): {exc}"]
        for error in validate_tour_document(tour_document):
            errors.append(f"$.artifacts[{index}] (tour {relative}): {error}")
    return errors


def validate_envelope_document(
    document: dict,
    base_dir: str | Path,
    catalog_dir: str | Path | None = None,
) -> list[str]:
    errors = schema.validate(document, _load_schema(ENVELOPE_SCHEMA))
    if errors:
        return errors

    try:
        task = load_task(document["task"], catalog_dir)
    except CatalogError as exc:
        return [f"$.task: {exc}"]

    status = document["status"]
    if status not in task.allowed_statuses:
        errors.append(
            f"$.status: task {task.id!r} allows {', '.join(task.allowed_statuses)}; got {status!r}"
        )

    summary = document["summary"]
    if len(summary) > task.summary_max:
        errors.append(
            f"$.summary: task {task.id!r} allows at most {task.summary_max} item(s); got {len(summary)}"
        )
    for index, item in enumerate(summary):
        if len(item) > task.summary_item_max:
            errors.append(
                f"$.summary[{index}]: task {task.id!r} allows at most "
                f"{task.summary_item_max} characters; got {len(item)}"
            )

    checks = document.get("checks") or []
    artifacts = document.get("artifacts") or []
    question = document.get("question")

    if status == "needs_input":
        if task.question_required and question is None:
            errors.append("$.question: status needs_input requires a question")
    elif question is not None:
        errors.append("$.question: only allowed when status is needs_input")

    if question is not None:
        choices = question["choices"]
        if not (task.question_choices_min <= len(choices) <= task.question_choices_max):
            errors.append(
                f"$.question.choices: task {task.id!r} allows "
                f"{task.question_choices_min}-{task.question_choices_max} choices; got {len(choices)}"
            )
        if len(set(choices)) != len(choices):
            errors.append("$.question.choices: choices must be unique")

    if status == "done":
        if task.require_checks and not checks:
            errors.append(
                f"$.checks: task {task.id!r} requires at least one check before status done"
            )
        if task.require_all_checks_pass:
            for index, check in enumerate(checks):
                if check["result"] != "pass":
                    errors.append(
                        f"$.checks[{index}]: {check['name']!r} has result {check['result']!r}; "
                        "task requires every check to pass for status done"
                    )
        for required_type in task.required_artifacts:
            if not any(item["type"] == required_type for item in artifacts):
                errors.append(
                    f"$.artifacts: task {task.id!r} requires a {required_type!r} artifact for status done"
                )

    for index, artifact in enumerate(artifacts):
        errors.extend(_artifact_errors(Path(base_dir), artifact, index))

    return errors


def validate_envelope_file(
    envelope_path: str | Path,
    catalog_dir: str | Path | None = None,
) -> list[str]:
    try:
        document = read_json_file(envelope_path)
    except ValueError as exc:
        return [str(exc)]
    return validate_envelope_document(document, Path(envelope_path).resolve().parent, catalog_dir)


def load_valid_envelope(
    envelope_path: str | Path,
    catalog_dir: str | Path | None = None,
) -> dict:
    document = read_json_file(envelope_path)
    errors = validate_envelope_document(document, Path(envelope_path).resolve().parent, catalog_dir)
    if errors:
        raise ValueError(f"{envelope_path}: invalid envelope:\n- " + "\n- ".join(errors))
    return document
