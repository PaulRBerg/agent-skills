from __future__ import annotations

import json
import select
import subprocess
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPT = REPO_ROOT / "skills" / "orchestration" / "scripts" / "watch-codex-wave.sh"


class WatchCodexWaveTests(unittest.TestCase):
    def test_wrapper_forwards_termination_and_cancellation_status(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            progress = Path(directory) / "missing.progress.jsonl"
            with subprocess.Popen(
                [str(SCRIPT), "--agent", "A1", "10", str(progress), "--digest-seconds", "0.1"],
                cwd=directory,
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            ) as process:
                try:
                    assert process.stdout is not None
                    ready, _, _ = select.select([process.stdout], [], [], 2)
                    self.assertTrue(ready, "watcher did not start")
                    self.assertEqual(json.loads(process.stdout.readline())["type"], "watcher.digest")
                    process.terminate()
                    output, stderr = process.communicate(timeout=2)
                finally:
                    if process.poll() is None:
                        process.kill()
                        process.communicate()
            self.assertEqual(process.returncode, 143, stderr)
            self.assertEqual(json.loads(output.splitlines()[-1])["type"], "watcher.cancelled")

    def test_multiple_agents_digest_delayed_creation_and_exact_settlement(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            first = root / "a.progress.jsonl"
            second = root / "b.progress.jsonl"

            with subprocess.Popen(
                [
                    "bash",
                    str(SCRIPT),
                    "--agent",
                    "A1",
                    "10",
                    str(first),
                    "--agent",
                    "A2",
                    "20",
                    str(second),
                    "--digest-seconds",
                    "0.04",
                    "--poll-seconds",
                    "0.01",
                ],
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            ) as process:
                try:
                    assert process.stdout is not None
                    ready, _, _ = select.select([process.stdout], [], [], 2)
                    self.assertTrue(ready, "watcher did not emit an initial digest")
                    first_line = process.stdout.readline()
                    self.assertEqual(json.loads(first_line)["type"], "watcher.digest")
                    first.write_text(
                        '{"type":"item.completed","item":{"type":"command_execution","command":"just test","status":"completed"}}\n'
                        '{"type":"handoff.completed","elapsed_seconds":1}\n'
                    )
                    second.write_text(
                        '{"type":"item.completed","item":{"type":"file_change","status":"completed"}}\n'
                        '{"type":"handoff.failed","reason":"timeout","elapsed_seconds":2}\n'
                    )
                    output, stderr = process.communicate(timeout=5)
                finally:
                    if process.poll() is None:
                        process.kill()
                        process.communicate()
            self.assertEqual(process.returncode, 1, stderr)
            records = [json.loads(line) for line in (first_line + output).splitlines()]
            self.assertTrue(
                any(record["type"] == "watcher.digest" and record["noRecentActivity"] for record in records)
            )
            sentinels = [record for record in records if record["type"] == "watcher.sentinel"]
            self.assertEqual([record["agentId"] for record in sentinels], ["A1", "A2"])
            self.assertEqual(sentinels[1]["reason"], "timeout")
            settlements = [record for record in records if record["type"] == "watcher.settlement"]
            self.assertEqual(settlements[0]["settledPercentage"], 50)
            self.assertEqual(settlements[0]["bar"], "█████░░░░░")
            self.assertEqual(settlements[-1]["settledPercentage"], 100)
            self.assertEqual(settlements[-1]["bar"], "██████████")

    def test_error_and_cancellation_sentinels_settle(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for reason in ("error", "cancelled"):
                progress = root / f"{reason}.jsonl"
                progress.write_text(json.dumps({"type": "handoff.failed", "reason": reason}) + "\n")
                result = subprocess.run(
                    ["bash", str(SCRIPT), "--agent", reason, "2", str(progress), "--poll-seconds", "0.01"],
                    check=False,
                    text=True,
                    capture_output=True,
                    timeout=2,
                )
                self.assertEqual(result.returncode, 1)
                records = [json.loads(line) for line in result.stdout.splitlines()]
                self.assertEqual(records[0]["reason"], reason)
                self.assertEqual(records[-1]["settled"], 1)

    def test_buffers_partial_utf8_until_the_line_is_complete(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            progress = Path(directory) / "split-utf8.progress.jsonl"
            progress.write_bytes(b'{"type":"item.completed","item":{"type":"agent_message","text":"caf\xc3')
            with subprocess.Popen(
                [
                    "bash",
                    str(SCRIPT),
                    "--agent",
                    "A1",
                    "10",
                    str(progress),
                    "--digest-seconds",
                    "0.04",
                    "--poll-seconds",
                    "0.01",
                ],
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            ) as process:
                try:
                    assert process.stdout is not None
                    ready, _, _ = select.select([process.stdout], [], [], 2)
                    self.assertTrue(ready, "watcher did not emit a digest for the partial line")
                    digest = json.loads(process.stdout.readline())
                    self.assertEqual(digest["type"], "watcher.digest")
                    self.assertEqual(digest["eventCount"], 0)
                    with progress.open("ab") as handle:
                        handle.write(b'\xa9"}}\n{"type":"handoff.completed"}\n')
                    output, stderr = process.communicate(timeout=5)
                finally:
                    if process.poll() is None:
                        process.kill()
                        process.communicate()
            self.assertEqual(process.returncode, 0, stderr)
            sentinel = next(
                record for record in map(json.loads, output.splitlines()) if record["type"] == "watcher.sentinel"
            )
            self.assertEqual(sentinel["eventCount"], 1)

    def test_no_sentinel_backstop_settles_as_failed(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            progress = Path(directory) / "missing.progress.jsonl"
            result = subprocess.run(
                [
                    "bash",
                    str(SCRIPT),
                    "--agent",
                    "A1",
                    "0.03",
                    str(progress),
                    "--no-sentinel-grace-seconds",
                    "0.02",
                    "--poll-seconds",
                    "0.01",
                ],
                check=False,
                text=True,
                capture_output=True,
                timeout=2,
            )
            self.assertEqual(result.returncode, 1, result.stderr)
            records = [json.loads(line) for line in result.stdout.splitlines()]
            sentinel = next(record for record in records if record["type"] == "watcher.sentinel")
            self.assertEqual(sentinel["status"], "failed")
            self.assertEqual(sentinel["reason"], "no-sentinel")
            self.assertEqual(sentinel["sentinel"], {"type": "handoff.failed", "reason": "no-sentinel"})
            self.assertEqual(records[-1]["type"], "watcher.settlement")
            self.assertEqual(records[-1]["settled"], 1)

    def test_late_sentinel_after_backstop_is_ignored(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            stalled = root / "stalled.progress.jsonl"
            healthy = root / "healthy.progress.jsonl"
            stalled.write_text("")
            healthy.write_text("")

            with subprocess.Popen(
                [
                    "bash",
                    str(SCRIPT),
                    "--agent",
                    "A1",
                    "0.03",
                    str(stalled),
                    "--agent",
                    "A2",
                    "2",
                    str(healthy),
                    "--no-sentinel-grace-seconds",
                    "0.02",
                    "--poll-seconds",
                    "0.01",
                ],
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            ) as process:
                try:
                    assert process.stdout is not None
                    ready, _, _ = select.select([process.stdout], [], [], 2)
                    self.assertTrue(ready, "watcher did not emit a no-sentinel record")
                    first_line = process.stdout.readline()
                    first_record = json.loads(first_line)
                    self.assertEqual(first_record["type"], "watcher.sentinel")
                    self.assertEqual(first_record["agentId"], "A1")
                    self.assertEqual(first_record["reason"], "no-sentinel")
                    with stalled.open("a") as handle:
                        handle.write('{"type":"handoff.completed","elapsed_seconds":1}\n')
                    with healthy.open("a") as handle:
                        handle.write('{"type":"handoff.completed","elapsed_seconds":2}\n')
                    output, stderr = process.communicate(timeout=5)
                finally:
                    if process.poll() is None:
                        process.kill()
                        process.communicate()
            self.assertEqual(process.returncode, 1, stderr)
            records = [json.loads(line) for line in (first_line + output).splitlines()]
            self.assertFalse(any(record["type"] == "watcher.failed" for record in records))
            sentinels = [record for record in records if record["type"] == "watcher.sentinel"]
            self.assertEqual([record["agentId"] for record in sentinels], ["A1", "A2"])
            self.assertEqual(sentinels[0]["reason"], "no-sentinel")
            self.assertEqual(sentinels[1]["status"], "completed")
            self.assertEqual(records[-1]["settled"], 2)

    def test_current_codex_events_are_privacy_minimal_activity(self) -> None:
        cases = {
            "agent_message": (
                {"type": "item.completed", "item": {"type": "agent_message", "text": "private message"}},
                {"type": "agent_message"},
            ),
            "reasoning": (
                {"type": "item.completed", "item": {"type": "reasoning", "text": "private reasoning"}},
                {"type": "reasoning"},
            ),
            "command_execution": (
                {
                    "type": "item.completed",
                    "item": {
                        "type": "command_execution",
                        "command": "just test",
                        "status": "completed",
                        "aggregated_output": "private output",
                    },
                },
                {"type": "command_execution", "command": "just test", "status": "completed"},
            ),
            "file_change": (
                {
                    "type": "item.completed",
                    "item": {
                        "type": "file_change",
                        "status": "completed",
                        "changes": [{"path": "private.txt", "kind": "update"}],
                    },
                },
                {"type": "file_change", "status": "completed"},
            ),
            "mcp_tool_call": (
                {
                    "type": "item.completed",
                    "item": {
                        "type": "mcp_tool_call",
                        "server": "github",
                        "tool": "search",
                        "status": "completed",
                        "arguments": {"query": "private query"},
                        "result": {"content": ["private result"]},
                    },
                },
                {"type": "mcp_tool_call", "server": "github", "tool": "search", "status": "completed"},
            ),
            "collab_tool_call": (
                {
                    "type": "item.completed",
                    "item": {
                        "type": "collab_tool_call",
                        "tool": "spawn_agent",
                        "status": "completed",
                        "prompt": "private prompt",
                        "sender_thread_id": "sender",
                        "receiver_thread_ids": ["receiver"],
                        "agents_states": {"receiver": {"message": "private message"}},
                    },
                },
                {"type": "collab_tool_call", "tool": "spawn_agent", "status": "completed"},
            ),
            "tool_call": (
                {"type": "item.started", "item": {"type": "tool_call", "tool": "private tool"}},
                {"type": "tool_call"},
            ),
            "function_call_output": (
                {
                    "type": "item.completed",
                    "item": {"type": "function_call_output", "name": "private function"},
                },
                {"type": "function_call_output"},
            ),
            "hook_prompt": (
                {"type": "item.started", "item": {"type": "hook_prompt", "id": "private hook id"}},
                {"type": "hook_prompt"},
            ),
            "sub_agent_activity": (
                {
                    "type": "item.completed",
                    "item": {"type": "sub_agent_activity", "kind": "completed", "id": "private item id"},
                },
                {"type": "sub_agent_activity"},
            ),
            "web_search": (
                {"type": "item.completed", "item": {"type": "web_search", "query": "private query"}},
                {"type": "web_search"},
            ),
            "todo_list": (
                {
                    "type": "item.completed",
                    "item": {"type": "todo_list", "items": [{"text": "private task", "completed": False}]},
                },
                {"type": "todo_list"},
            ),
            "item_error": (
                {"type": "item.completed", "item": {"type": "error", "message": "private error"}},
                {"type": "error"},
            ),
            "stream_error": (
                {"type": "error", "message": "private error"},
                {"type": "error"},
            ),
        }
        for name, (event, expected_activity) in cases.items():
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                progress = Path(directory) / f"{name}.progress.jsonl"
                progress.write_text(json.dumps(event) + "\n")

                with subprocess.Popen(
                    [
                        "bash",
                        str(SCRIPT),
                        "--agent",
                        "A1",
                        "2",
                        str(progress),
                        "--digest-seconds",
                        "0.02",
                        "--poll-seconds",
                        "0.01",
                    ],
                    text=True,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                ) as process:
                    try:
                        assert process.stdout is not None
                        ready, _, _ = select.select([process.stdout], [], [], 2)
                        self.assertTrue(ready, "watcher did not emit a digest")
                        first_line = process.stdout.readline()
                        with progress.open("a") as handle:
                            handle.write('{"type":"handoff.completed"}\n')
                        output, stderr = process.communicate(timeout=2)
                    finally:
                        if process.poll() is None:
                            process.kill()
                            process.communicate()
                self.assertEqual(process.returncode, 0, stderr)
                records = [json.loads(line) for line in (first_line + output).splitlines()]
                digest = next(record for record in records if record["type"] == "watcher.digest")
                self.assertFalse(digest["noRecentActivity"])
                self.assertEqual(digest["eventCount"], 1)
                self.assertEqual(digest["lastActivity"], expected_activity)
                sentinel_index = next(
                    index for index, record in enumerate(records) if record["type"] == "watcher.sentinel"
                )
                self.assertLess(records.index(digest), sentinel_index)

    def test_invariant_exits_emit_watcher_failed(self) -> None:
        cases = {
            "malformed-json": (b"{\n", "malformed-progress"),
            "invalid-utf8": (b'{"text":"\xff"}\n', "malformed-progress"),
            "non-object": (b"[]\n", "non-object-progress"),
            "duplicate-sentinel": (
                b'{"type":"handoff.completed"}\n{"type":"handoff.failed"}\n',
                "duplicate-sentinel",
            ),
        }
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            unreadable = root / "unreadable"
            unreadable.mkdir()
            for name, (content, reason) in cases.items():
                with self.subTest(name=name):
                    progress = root / f"{name}.jsonl"
                    progress.write_bytes(content)
                    result = subprocess.run(
                        ["bash", str(SCRIPT), "--agent", "A1", "2", str(progress), "--poll-seconds", "0.01"],
                        check=False,
                        text=True,
                        capture_output=True,
                        timeout=2,
                    )
                    self.assertNotEqual(result.returncode, 0)
                    records = [json.loads(line) for line in result.stdout.splitlines()]
                    failure = next(record for record in records if record["type"] == "watcher.failed")
                    self.assertEqual(failure["agentId"], "A1")
                    self.assertEqual(failure["reason"], reason)
                    self.assertIn("elapsedSeconds", failure)

            result = subprocess.run(
                ["bash", str(SCRIPT), "--agent", "A1", "2", str(unreadable), "--poll-seconds", "0.01"],
                check=False,
                text=True,
                capture_output=True,
                timeout=2,
            )
            self.assertNotEqual(result.returncode, 0)
            records = [json.loads(line) for line in result.stdout.splitlines()]
            failure = next(record for record in records if record["type"] == "watcher.failed")
            self.assertEqual(failure["agentId"], "A1")
            self.assertEqual(failure["reason"], "unreadable-progress")
            self.assertIn("elapsedSeconds", failure)


if __name__ == "__main__":
    unittest.main()
