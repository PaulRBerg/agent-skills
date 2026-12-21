#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.14"
# dependencies = []
# ///
"""Watch one Orchestration wave and emit machine-readable JSONL records."""

import json
import math
import signal
import sys
import time
from os import SEEK_END
from pathlib import Path

ACTIVITY_FIELDS = {
    "agent_message": (),
    "reasoning": (),
    "command_execution": ("command", "status"),
    "file_change": ("status",),
    "mcp_tool_call": ("server", "tool", "status"),
    "tool_call": (),
    "function_call_output": (),
    "hook_prompt": (),
    "sub_agent_activity": (),
    "collab_tool_call": ("tool", "status"),
    "web_search": (),
    "todo_list": (),
    "error": (),
}


def fail(message: str, code: int = 64) -> None:
    print(f"ERROR: {message}", file=sys.stderr)
    raise SystemExit(code)


def emit(record: dict) -> None:
    print(json.dumps(record, separators=(",", ":"), sort_keys=True), flush=True)


agents: list[dict] = []
digest_seconds = 300.0
poll_seconds = 0.2
no_sentinel_grace_seconds = 120.0
arguments = sys.argv[1:]
index = 0
while index < len(arguments):
    argument = arguments[index]
    if argument == "--agent":
        if index + 3 >= len(arguments):
            fail("--agent requires ID BUDGET_SECONDS PROGRESS_FILE")
        agent_id, raw_budget, raw_path = arguments[index + 1 : index + 4]
        try:
            budget = float(raw_budget)
        except ValueError:
            fail(f"invalid budget for {agent_id}: {raw_budget}")
        if not agent_id or budget <= 0:
            fail("agent ID must be non-empty and budget must be positive")
        agents.append(
            {
                "id": agent_id,
                "budget": budget,
                "path": Path(raw_path),
                "offset": 0,
                "partial": b"",
                "events": 0,
                "lastActivity": None,
                "settled": False,
                "sentinel": None,
            }
        )
        index += 4
    elif argument in {"--digest-seconds", "--poll-seconds", "--no-sentinel-grace-seconds"}:
        if index + 1 >= len(arguments):
            fail(f"{argument} requires a value")
        try:
            value = float(arguments[index + 1])
        except ValueError:
            fail(f"invalid value for {argument}: {arguments[index + 1]}")
        if value < 0 or (value == 0 and argument != "--no-sentinel-grace-seconds"):
            fail(f"{argument} must be {'non-negative' if argument == '--no-sentinel-grace-seconds' else 'positive'}")
        if argument == "--digest-seconds":
            digest_seconds = value
        elif argument == "--poll-seconds":
            poll_seconds = value
        else:
            no_sentinel_grace_seconds = value
        index += 2
    else:
        fail(f"unknown argument: {argument}")

if not agents:
    fail("at least one --agent triple is required")
ids = [agent["id"] for agent in agents]
if len(ids) != len(set(ids)):
    fail("agent IDs must be unique")
paths = [str(agent["path"].resolve()) for agent in agents]
if len(paths) != len(set(paths)):
    fail("progress files must be unique")

started = time.monotonic()


def elapsed() -> int:
    return math.floor(time.monotonic() - started)


def settlement() -> None:
    settled = sum(agent["settled"] for agent in agents)
    total = len(agents)
    filled = min(10, math.floor(10 * settled / total + 0.5))
    percentage = math.floor(100 * settled / total + 0.5)
    emit(
        {
            "type": "watcher.settlement",
            "elapsedSeconds": elapsed(),
            "settled": settled,
            "total": total,
            "settledPercentage": percentage,
            "bar": "█" * filled + "░" * (10 - filled),
        }
    )


def cancel(_signum, _frame) -> None:
    emit(
        {
            "type": "watcher.cancelled",
            "elapsedSeconds": elapsed(),
            "settled": sum(agent["settled"] for agent in agents),
            "total": len(agents),
        }
    )
    raise SystemExit(143)


signal.signal(signal.SIGTERM, cancel)
signal.signal(signal.SIGINT, cancel)


def process_line(agent: dict, encoded_line: bytes) -> None:
    try:
        line = encoded_line.decode("utf-8")
    except UnicodeDecodeError as exc:
        emit(
            {
                "type": "watcher.failed",
                "agentId": agent["id"],
                "reason": "malformed-progress",
                "elapsedSeconds": elapsed(),
            }
        )
        fail(f"{agent['id']} progress contains invalid UTF-8: {exc}", 65)
    if not line.strip():
        return
    try:
        event = json.loads(line)
    except json.JSONDecodeError as exc:
        emit(
            {
                "type": "watcher.failed",
                "agentId": agent["id"],
                "reason": "malformed-progress",
                "line": line,
                "elapsedSeconds": elapsed(),
            }
        )
        fail(f"{agent['id']} progress contains malformed JSON: {exc}", 65)
    if not isinstance(event, dict):
        emit(
            {
                "type": "watcher.failed",
                "agentId": agent["id"],
                "reason": "non-object-progress",
                "elapsedSeconds": elapsed(),
            }
        )
        fail(f"{agent['id']} progress event must be an object", 65)
    event_type = event.get("type")
    if event_type in {"handoff.completed", "handoff.failed"}:
        if agent["settled"]:
            # A real sentinel landing after the no-sentinel backstop keeps the
            # backstop verdict; only a second wrapper sentinel is an invariant failure.
            if agent["sentinel"].get("reason") == "no-sentinel":
                return
            emit(
                {
                    "type": "watcher.failed",
                    "agentId": agent["id"],
                    "reason": "duplicate-sentinel",
                    "elapsedSeconds": elapsed(),
                }
            )
            fail(f"{agent['id']} progress contains multiple sentinels", 65)
        agent["settled"] = True
        agent["sentinel"] = event
        emit(
            {
                "type": "watcher.sentinel",
                "agentId": agent["id"],
                "status": "completed" if event_type == "handoff.completed" else "failed",
                "reason": event.get("reason"),
                "elapsedSeconds": elapsed(),
                "budgetSeconds": agent["budget"],
                "eventCount": agent["events"],
                "sentinel": event,
            }
        )
        settlement()
        return
    agent["events"] += 1
    if event_type == "error":
        agent["lastActivity"] = {"type": "error"}
        return
    item = event.get("item") if isinstance(event.get("item"), dict) else {}
    item_type = item.get("type")
    fields = ACTIVITY_FIELDS.get(item_type)
    if fields is not None:
        activity = {"type": item_type}
        for field in fields:
            if item.get(field) is not None:
                activity[field] = item[field]
        agent["lastActivity"] = activity


def read_new(agent: dict) -> None:
    path = agent["path"]
    if not path.exists():
        return
    try:
        with path.open("rb") as handle:
            end = handle.seek(0, SEEK_END)
            handle.seek(agent["offset"])
            while agent["offset"] < end:
                line = handle.readline(end - agent["offset"])
                if not line:
                    break
                agent["offset"] += len(line)
                if line.endswith(b"\n"):
                    process_line(agent, agent["partial"] + line[:-1])
                    agent["partial"] = b""
                else:
                    agent["partial"] += line
    except OSError as exc:
        emit(
            {
                "type": "watcher.failed",
                "agentId": agent["id"],
                "reason": "unreadable-progress",
                "elapsedSeconds": elapsed(),
            }
        )
        fail(f"cannot read {path}: {exc}", 66)


next_digest = started + digest_seconds
while not all(agent["settled"] for agent in agents):
    for agent in agents:
        read_new(agent)
    now = time.monotonic()
    for agent in agents:
        if agent["settled"] or now - started <= agent["budget"] + no_sentinel_grace_seconds:
            continue
        sentinel = {"type": "handoff.failed", "reason": "no-sentinel"}
        agent["settled"] = True
        agent["sentinel"] = sentinel
        emit(
            {
                "type": "watcher.sentinel",
                "agentId": agent["id"],
                "status": "failed",
                "reason": "no-sentinel",
                "elapsedSeconds": elapsed(),
                "budgetSeconds": agent["budget"],
                "eventCount": agent["events"],
                "sentinel": sentinel,
            }
        )
        settlement()
    if now >= next_digest and not all(agent["settled"] for agent in agents):
        for agent in agents:
            if agent["settled"]:
                continue
            emit(
                {
                    "type": "watcher.digest",
                    "agentId": agent["id"],
                    "elapsedSeconds": elapsed(),
                    "budgetSeconds": agent["budget"],
                    "eventCount": agent["events"],
                    "lastActivity": agent["lastActivity"],
                    "noRecentActivity": agent["lastActivity"] is None,
                    "progressFileExists": agent["path"].exists(),
                }
            )
        while next_digest <= now:
            next_digest += digest_seconds
    if not all(agent["settled"] for agent in agents):
        time.sleep(poll_seconds)

raise SystemExit(1 if any(agent["sentinel"].get("type") == "handoff.failed" for agent in agents) else 0)
