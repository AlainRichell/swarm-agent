"""Task catalog loading (TOML files under catalog/tasks)."""

from __future__ import annotations

import os
import tomllib
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STATUSES = ("done", "needs_input", "blocked")


class CatalogError(Exception):
    """Raised when a task definition is missing or invalid."""


@dataclass(frozen=True)
class Task:
    id: str
    version: int
    title: str
    when: str
    path: Path
    allowed_statuses: tuple[str, ...]
    summary_max: int
    summary_item_max: int
    require_checks: bool
    require_all_checks_pass: bool
    required_artifacts: tuple[str, ...]
    question_required: bool
    question_choices_min: int
    question_choices_max: int
    procedure: tuple[str, ...]
    checks: tuple[str, ...]
    presentation: str


def default_catalog_dir() -> Path:
    configured = os.environ.get("SWARM_CATALOG")
    return Path(configured) if configured else ROOT / "catalog"


def _require(data: dict, key: str, path: Path):
    if key not in data:
        raise CatalogError(f"{path}: missing required field {key!r}")
    return data[key]


def load_task(task_id: str, catalog_dir: str | os.PathLike | None = None) -> Task:
    root = Path(catalog_dir) if catalog_dir is not None else default_catalog_dir()
    path = root / "tasks" / f"{task_id}.toml"
    if not path.is_file():
        raise CatalogError(f"unknown task {task_id!r}: no catalog entry at {path}")
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except tomllib.TOMLDecodeError as exc:
        raise CatalogError(f"{path}: invalid TOML: {exc}") from exc
    except OSError as exc:
        raise CatalogError(f"{path}: cannot read: {exc}") from exc

    if data.get("id") != task_id:
        raise CatalogError(f"{path}: id must match filename ({task_id!r}); got {data.get('id')!r}")

    statuses = tuple(_require(data, "allowed_statuses", path))
    bad_statuses = [status for status in statuses if status not in STATUSES]
    if bad_statuses:
        raise CatalogError(f"{path}: unknown status(es) {bad_statuses}; allowed: {list(STATUSES)}")

    def as_int(key: str, default: int | None = None) -> int:
        value = data.get(key, default)
        if not isinstance(value, int) or isinstance(value, bool):
            raise CatalogError(f"{path}: {key} must be an integer")
        return value

    def as_bool(key: str, default: bool | None = None) -> bool:
        value = data.get(key, default)
        if not isinstance(value, bool):
            raise CatalogError(f"{path}: {key} must be a boolean")
        return value

    artifacts = tuple(data.get("required_artifacts", []))
    if any(not isinstance(item, str) for item in artifacts):
        raise CatalogError(f"{path}: required_artifacts must be a list of strings")

    task = Task(
        id=task_id,
        version=as_int("version", 1),
        title=str(_require(data, "title", path)),
        when=str(_require(data, "when", path)),
        path=path,
        allowed_statuses=statuses,
        summary_max=as_int("summary_max", 3),
        summary_item_max=as_int("summary_item_max", 90),
        require_checks=as_bool("require_checks", False),
        require_all_checks_pass=as_bool("require_all_checks_pass", False),
        required_artifacts=artifacts,
        question_required=as_bool("question_required", False),
        question_choices_min=as_int("question_choices_min", 2),
        question_choices_max=as_int("question_choices_max", 4),
        procedure=tuple(str(item) for item in data.get("procedure", [])),
        checks=tuple(str(item) for item in data.get("checks", [])),
        presentation=str(data.get("presentation", "")),
    )

    if task.summary_max < 1 or task.summary_max > 3:
        raise CatalogError(f"{path}: summary_max must be between 1 and 3")
    if task.summary_item_max < 20 or task.summary_item_max > 90:
        raise CatalogError(f"{path}: summary_item_max must be between 20 and 90")
    if task.question_choices_min < 2 or task.question_choices_max > 4:
        raise CatalogError(f"{path}: question_choices range must sit inside 2-4")
    if task.question_choices_min > task.question_choices_max:
        raise CatalogError(f"{path}: question_choices_min > question_choices_max")
    if not task.procedure:
        raise CatalogError(f"{path}: procedure must not be empty")
    return task


def list_tasks(catalog_dir: str | os.PathLike | None = None) -> list[Task]:
    root = Path(catalog_dir) if catalog_dir is not None else default_catalog_dir()
    tasks_dir = root / "tasks"
    if not tasks_dir.is_dir():
        raise CatalogError(f"catalog tasks directory not found: {tasks_dir}")
    tasks = []
    for path in sorted(tasks_dir.glob("*.toml")):
        tasks.append(load_task(path.stem, catalog_dir=root))
    return tasks
