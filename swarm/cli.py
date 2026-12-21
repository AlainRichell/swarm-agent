"""SWARM command line interface."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from . import __version__
from .browser_check import TourCheckError, format_tour_check, run_tour_check
from .catalog import CatalogError, list_tasks, load_task
from .player import serve_tour
from .render import render_envelope
from .validate import (
    load_valid_envelope,
    read_json_file,
    validate_envelope_file,
    validate_tour_file,
)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="swarm",
        description="SWARM: a task catalog, a short response contract, and guided UI tours for coding agents.",
    )
    parser.add_argument("--version", action="version", version=f"%(prog)s {__version__}")
    sub = parser.add_subparsers(dest="command", required=True)

    validate_parser = sub.add_parser("validate", help="validate an envelope or a tour")
    validate_sub = validate_parser.add_subparsers(dest="target", required=True)

    envelope_parser = validate_sub.add_parser("envelope", help="validate envelope.json against its schema and task")
    envelope_parser.add_argument("path")
    envelope_parser.add_argument("--catalog", default=None, help="catalog directory (default: SWARM catalog)")

    tour_parser = validate_sub.add_parser("tour", help="validate tour.json against the tour schema")
    tour_parser.add_argument("path")

    render_parser = sub.add_parser("render", help="render a valid envelope as the canonical short reply")
    render_parser.add_argument("path")
    render_parser.add_argument("--catalog", default=None, help="catalog directory (default: SWARM catalog)")

    catalog_parser = sub.add_parser("catalog", help="inspect the task catalog")
    catalog_sub = catalog_parser.add_subparsers(dest="action", required=True)
    catalog_list = catalog_sub.add_parser("list", help="list available tasks")
    catalog_list.add_argument("--catalog", default=None, help="catalog directory")
    catalog_show = catalog_sub.add_parser("show", help="show one task definition")
    catalog_show.add_argument("task")
    catalog_show.add_argument("--catalog", default=None, help="catalog directory")

    serve_parser = sub.add_parser("serve", help="serve a tour through the local overlay player")
    serve_parser.add_argument("--tour", required=True, help="path to tour.json")
    serve_parser.add_argument("--port", type=int, default=7777, help="player port (default: 7777)")
    serve_parser.add_argument("--open", action="store_true", help="open the tour in the default browser")
    serve_parser.add_argument("--verbose", action="store_true", help="log proxied requests")

    tour_tools = sub.add_parser("tour", help="guided tour tools")
    tour_sub = tour_tools.add_subparsers(dest="action", required=True)
    check_parser = tour_sub.add_parser("check", help="walk a tour in headless Chrome/Edge")
    check_parser.add_argument("path")
    check_parser.add_argument(
        "--vars",
        default=None,
        help="JSON object with test values for type steps, keyed by step id or selector",
    )
    check_parser.add_argument(
        "--proxy",
        default=None,
        help="base URL of `swarm serve`; verifies the overlay instead of the raw app",
    )
    check_parser.add_argument("--browser", default=None, help="explicit path to Chrome/Chromium/Edge")
    check_parser.add_argument("--timeout-ms", type=int, default=15000)
    check_parser.add_argument("--json", action="store_true", help="print the raw JSON result")

    return parser


def _cmd_validate(args: argparse.Namespace) -> int:
    if args.target == "envelope":
        errors = validate_envelope_file(args.path, args.catalog)
        if errors:
            print(f"INVALID envelope: {args.path}", file=sys.stderr)
            for error in errors:
                print(f"- {error}", file=sys.stderr)
            return 1
        document = read_json_file(args.path)
        print(
            f"OK envelope: {document['task']}, {document['status']}, "
            f"{len(document['summary'])} summary item(s), "
            f"{len(document.get('checks') or [])} check(s), "
            f"{len(document.get('artifacts') or [])} artifact(s)"
        )
        return 0

    errors = validate_tour_file(args.path)
    if errors:
        print(f"INVALID tour: {args.path}", file=sys.stderr)
        for error in errors:
            print(f"- {error}", file=sys.stderr)
        return 1
    document = read_json_file(args.path)
    print(f"OK tour: {document['id']}, {len(document['steps'])} step(s)")
    return 0


def _cmd_render(args: argparse.Namespace) -> int:
    try:
        envelope = load_valid_envelope(args.path, args.catalog)
    except ValueError as exc:
        print(str(exc), file=sys.stderr)
        return 1
    sys.stdout.write(render_envelope(envelope))
    return 0


def _cmd_catalog(args: argparse.Namespace) -> int:
    try:
        if args.action == "list":
            tasks = list_tasks(args.catalog)
            if not tasks:
                print("No tasks in catalog.")
                return 0
            width = max(len(task.id) for task in tasks)
            for task in tasks:
                print(f"{task.id.ljust(width)}  {task.title}")
            return 0

        task = load_task(args.task, args.catalog)
    except CatalogError as exc:
        print(f"catalog error: {exc}", file=sys.stderr)
        return 1

    print(f"{task.id} — {task.title} (v{task.version})")
    print(f"When: {task.when}")
    print(f"Statuses: {', '.join(task.allowed_statuses)}")
    print(f"Summary: max {task.summary_max} item(s), {task.summary_item_max} chars each")
    checks = "required, all must pass" if task.require_checks and task.require_all_checks_pass else (
        "required" if task.require_checks else "not required"
    )
    print(f"Checks: {checks}")
    print(f"Artifacts: {', '.join(task.required_artifacts) if task.required_artifacts else 'none required'}")
    if task.question_required:
        print(f"Question: required, {task.question_choices_min}-{task.question_choices_max} choices")
    print("Procedure:")
    for index, step in enumerate(task.procedure, start=1):
        print(f"  {index}. {step}")
    if task.checks:
        print("Checks to run:")
        for check in task.checks:
            print(f"  - {check}")
    if task.presentation:
        print(f"Presentation: {task.presentation}")
    return 0


def _cmd_serve(args: argparse.Namespace) -> int:
    try:
        serve_tour(args.tour, port=args.port, open_browser=args.open, quiet=not args.verbose)
    except ValueError as exc:
        print(f"serve error: {exc}", file=sys.stderr)
        return 1
    except OSError as exc:
        print(f"serve error: could not open port {args.port}: {exc}", file=sys.stderr)
        return 1
    return 0


def _cmd_tour(args: argparse.Namespace) -> int:
    try:
        result = run_tour_check(
            args.path,
            vars_path=args.vars,
            proxy_url=args.proxy,
            browser=args.browser,
            timeout_ms=args.timeout_ms,
        )
    except (TourCheckError, ValueError) as exc:
        print(str(exc), file=sys.stderr)
        return 1
    if args.json:
        print(json.dumps(result, indent=2, ensure_ascii=False))
    else:
        print(format_tour_check(result))
    return 0 if result.get("ok") else 1


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    if args.command == "validate":
        return _cmd_validate(args)
    if args.command == "render":
        return _cmd_render(args)
    if args.command == "catalog":
        return _cmd_catalog(args)
    if args.command == "serve":
        return _cmd_serve(args)
    if args.command == "tour":
        return _cmd_tour(args)
    parser.print_help()
    return 2
