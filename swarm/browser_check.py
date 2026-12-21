"""Python wrapper around the Node/DevTools tour checker."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
from pathlib import Path

from .validate import load_valid_tour

RUNNER = Path(__file__).resolve().parent / "runner" / "tour_check.mjs"


class TourCheckError(Exception):
    """Raised when the checker cannot run or does not return a result."""


def find_node() -> str:
    node = os.environ.get("SWARM_NODE") or shutil.which("node")
    if not node:
        raise TourCheckError(
            "Node.js was not found on PATH; `swarm tour check` needs Node 22+ "
            "(or set SWARM_NODE to the executable)"
        )
    return node


def run_tour_check(
    tour_path: str | Path,
    vars_path: str | Path | None = None,
    proxy_url: str | None = None,
    browser: str | None = None,
    timeout_ms: int = 15000,
) -> dict:
    load_valid_tour(tour_path)  # fail early with readable schema errors

    command = [
        find_node(),
        str(RUNNER),
        "--tour",
        str(Path(tour_path).resolve()),
        "--timeout-ms",
        str(timeout_ms),
    ]
    if vars_path:
        vars_file = Path(vars_path)
        if not vars_file.is_file():
            raise TourCheckError(f"vars file not found: {vars_file}")
        try:
            vars_data = json.loads(vars_file.read_text(encoding="utf-8"))
        except json.JSONDecodeError as exc:
            raise TourCheckError(f"{vars_file}: invalid JSON: {exc}") from exc
        if not isinstance(vars_data, dict):
            raise TourCheckError(f"{vars_file}: vars must be a JSON object")
        command += ["--vars", str(vars_file.resolve())]
    if proxy_url:
        command += ["--proxy", proxy_url]
    if browser:
        command += ["--browser", browser]

    timeout_seconds = max(60.0, timeout_ms / 1000.0 * 4 + 30.0)
    try:
        completed = subprocess.run(
            command,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout_seconds,
        )
    except subprocess.TimeoutExpired as exc:
        raise TourCheckError("tour check timed out before the browser finished") from exc
    except OSError as exc:
        raise TourCheckError(f"could not start Node.js: {exc}") from exc

    lines = [line for line in completed.stdout.splitlines() if line.strip()]
    if not lines:
        detail = completed.stderr.strip() or f"node exited with code {completed.returncode}"
        raise TourCheckError(f"tour check produced no result: {detail}")
    try:
        result = json.loads(lines[-1])
    except json.JSONDecodeError as exc:
        raise TourCheckError(f"tour check produced invalid JSON: {lines[-1][:300]}") from exc
    if not isinstance(result, dict) or "ok" not in result:
        raise TourCheckError(f"tour check returned an unexpected result: {lines[-1][:300]}")
    return result


def format_tour_check(result: dict) -> str:
    mode = result.get("mode") or "direct"
    raw_browser = Path(str(result.get("browser") or "browser")).name
    names = {"chrome.exe": "Chrome", "chrome": "Chrome", "msedge.exe": "Edge", "msedge": "Edge"}
    browser = names.get(raw_browser.lower(), raw_browser)
    seconds = (result.get("duration_ms") or 0) / 1000.0
    if result.get("ok"):
        return (
            f"OK tour '{result.get('tour')}': "
            f"{result.get('steps_completed')}/{result.get('steps')} steps via {mode} "
            f"({browser}, {seconds:.1f}s)"
        )
    where = ""
    if result.get("step") is not None:
        where = f" at step {result['step']}"
        if result.get("step_id"):
            where += f" ({result['step_id']})"
        if result.get("selector"):
            where += f" [{result['selector']}]"
    message = f"FAILED tour '{result.get('tour')}' via {mode}{where}: {result.get('error', 'unknown error')}"
    if result.get("steps_completed") is not None:
        message += f" ({result['steps_completed']} step(s) completed)"
    return message
