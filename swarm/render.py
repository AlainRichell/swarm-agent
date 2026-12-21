"""Deterministic text rendering of a SWARM envelope.

The LLM never writes the final user-facing message: it fills the envelope and
this module turns it into the fixed, short layout.
"""

from __future__ import annotations


def render_envelope(envelope: dict) -> str:
    status = envelope["status"]
    lines: list[str] = []

    if status == "done":
        lines.append(f"**Done — {envelope['title']}**")
    elif status == "blocked":
        lines.append(f"**Blocked — {envelope['title']}**")
    else:
        lines.append(f"**{envelope['title']}**")
    lines.append("")

    for item in envelope["summary"]:
        lines.append(f"- {item}")

    checks = envelope.get("checks") or []
    if checks:
        passed = sum(1 for check in checks if check["result"] == "pass")
        failed = [check["name"] for check in checks if check["result"] != "pass"]
        check_line = f"Checks: {passed}/{len(checks)} passed"
        if failed:
            check_line += " — not passing: " + ", ".join(failed)
        lines.append("")
        lines.append(check_line)

    changes = envelope.get("changes") or []
    if changes:
        suffix = f" ({changes[0]['path']})" if len(changes) == 1 else ""
        lines.append(f"Changed: {len(changes)} file{'s' if len(changes) != 1 else ''}{suffix}")

    for artifact in envelope.get("artifacts") or []:
        if artifact["type"] == "tour":
            label = artifact.get("label") or "guided tour"
            lines.append(f"Tour: {label} → {artifact['path']}")
        else:
            lines.append(f"Artifact: {artifact['type']} → {artifact['path']}")

    question = envelope.get("question")
    if question is not None:
        lines.append("")
        lines.append(question["text"])
        for index, choice in enumerate(question["choices"], start=1):
            lines.append(f"{index}. {choice}")
        lines.append("")
        lines.append("Reply with a number.")

    return "\n".join(lines).rstrip() + "\n"
