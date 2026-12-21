#!/usr/bin/env python3
"""Start the SWARM demo shop and its guided tour player with one command."""

from __future__ import annotations

import argparse
import json
import sys
import threading
import time
import webbrowser
from pathlib import Path
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parent.parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from demo import db as store  # noqa: E402
from demo.app import create_server  # noqa: E402
from swarm.player import make_player_server  # noqa: E402

TOUR_PATH = ROOT / ".swarm" / "runs" / "20261220-shop-admin" / "tour.json"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run the SWARM demo shop and its guided tour player.")
    parser.add_argument("--player-port", type=int, default=7777, help="player port (default: 7777)")
    parser.add_argument("--no-open", action="store_true", help="do not open the browser")
    parser.add_argument("--reset-db", action="store_true", help="delete and re-seed the demo database")
    parser.add_argument("--verbose", action="store_true", help="log requests from both servers")
    args = parser.parse_args(argv)

    tour_document = json.loads(TOUR_PATH.read_text(encoding="utf-8"))
    start = urlsplit(tour_document["start"])
    app_port = start.port or 8765
    if start.hostname not in ("127.0.0.1", "localhost"):
        print(f"demo error: tour start must be local, got {tour_document['start']}", file=sys.stderr)
        return 1

    try:
        demo = create_server(
            port=app_port,
            db_path=store.DEFAULT_DB,
            quiet=not args.verbose,
            reset_db=args.reset_db,
        )
    except OSError as exc:
        print(f"demo error: could not start the shop on port {app_port}: {exc}", file=sys.stderr)
        return 1
    try:
        player = make_player_server(TOUR_PATH, port=args.player_port, quiet=not args.verbose)
    except (OSError, ValueError) as exc:
        demo.server_close()
        print(f"demo error: could not start the player on port {args.player_port}: {exc}", file=sys.stderr)
        return 1

    demo_thread = threading.Thread(target=demo.serve_forever, daemon=True)
    player_thread = threading.Thread(target=player.serve_forever, daemon=True)
    demo_thread.start()
    player_thread.start()

    player_url = player.url
    print("SWARM demo is running.")
    print(f"  Open this:  {player_url}")
    print(f"  Raw shop:   http://127.0.0.1:{app_port}/  (no overlay; use the player URL for the tour)")
    print(f"  Admin:      {store.DEMO_USERNAME} / {store.DEMO_PASSWORD}")
    print("Press Ctrl+C to stop.")

    if not args.no_open:
        webbrowser.open(player_url)
    try:
        while True:
            time.sleep(0.5)
    except KeyboardInterrupt:
        print("\nStopping SWARM demo...")
    finally:
        player.shutdown()
        demo.shutdown()
        player.server_close()
        demo.server_close()
        player_thread.join(timeout=5)
        demo_thread.join(timeout=5)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
