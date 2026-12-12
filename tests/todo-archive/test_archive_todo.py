from __future__ import annotations

import contextlib
import importlib.util
import io
import pathlib
import stat
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]
SCRIPT_PATH = REPO_ROOT / "skills" / "todo-archive" / "scripts" / "archive_todo.py"
SPEC = importlib.util.spec_from_file_location("archive_todo", SCRIPT_PATH)
assert SPEC is not None and SPEC.loader is not None
archive_todo = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = archive_todo
SPEC.loader.exec_module(archive_todo)


class RenderTests(unittest.TestCase):
    def test_remaining_todo_preserves_task_free_sections(self) -> None:
        source = """# TODO

- [x] Archive me

## Fixes

### Fix this 1

Explanation that must not be removed.

### Fix this 2

More non-task content.
"""

        tree = archive_todo.parse_document(source.splitlines(keepends=True))
        archive_todo.mark_tasks(tree, hint=None, in_section=True)

        remaining = archive_todo.finalize(archive_todo.render(tree, archive=False), fallback_heading="# TODO\n")

        self.assertEqual(
            remaining,
            """# TODO

## Fixes

### Fix this 1

Explanation that must not be removed.

### Fix this 2

More non-task content.
""",
        )

    def test_fenced_examples_preserve_markdown_and_do_not_count_as_tasks_or_headings(self) -> None:
        fences = (
            "````markdown\r\n"
            "# Example heading\r\n"
            "- [x] Example task\r\n"
            "```\r\n"
            "```` still in the block\r\n"
            "## Still an example\r\n"
            "\r\n\r\n\r\n"
            "````` \r\n\r\n"
            "~~~md\r\n"
            "### Tilde example\r\n"
            "- [X] Another example task\r\n"
            "````\r\n"
            "~~~\r\n"
        )
        tasks = "# TODO\r\n\r\n- [x] Archive me\r\n"
        tree = archive_todo.parse_document((fences + "\r\n" + tasks).splitlines(keepends=True))
        archive_todo.mark_tasks(tree, hint=None, in_section=True)

        self.assertEqual(archive_todo.collect_matching_headings(tree, "example"), [])
        self.assertEqual(archive_todo.count_tasks(tree, True), 1)
        self.assertEqual(archive_todo.finalize(archive_todo.render(tree, True), "# TODO\n"), tasks)
        self.assertEqual(archive_todo.finalize(archive_todo.render(tree, False), "# TODO\n"), fences)

    def test_nested_fence_stays_with_its_task(self) -> None:
        parent = "- [ ] Parent\n  ~~~\n- [x] Fenced example\n## Example heading\n  ~~~~\n"
        tree = archive_todo.parse_document((parent + "  - [x] Archive me\n").splitlines(keepends=True))
        archive_todo.mark_tasks(tree, hint=None, in_section=True)

        self.assertEqual(archive_todo.count_tasks(tree, True), 1)
        self.assertEqual(archive_todo.render(tree, False), parent)


class ArchiveCommandTests(unittest.TestCase):
    def run_helper(self, root: pathlib.Path, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, str(SCRIPT_PATH), "--root", str(root), *args],
            check=False,
            capture_output=True,
            text=True,
        )

    def test_requires_todo_under_ai_directory(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = pathlib.Path(temp_dir).resolve()
            root_todo = root / "TODO.md"
            source = "# TODO\n\n- [x] Root task\n"
            root_todo.write_text(source, encoding="utf-8")

            result = self.run_helper(root, "--date", "2026-07-06")

            self.assertEqual(result.returncode, 1)
            self.assertIn(f"TODO.md not found: {root / '.ai/TODO.md'}", result.stderr)
            self.assertEqual(root_todo.read_text(encoding="utf-8"), source)
            self.assertFalse((root / ".ai/todos").exists())

    def test_archives_into_month_directories_for_both_date_formats(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = pathlib.Path(temp_dir).resolve()
            todo_path = root / ".ai/TODO.md"
            todo_path.parent.mkdir()
            todo_path.write_text("# TODO\n\n- [x] First\n- [ ] Keep\n", encoding="utf-8")

            result = self.run_helper(root, "--date", "2026-07-06")

            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertTrue((root / ".ai/todos/2026-07/06.md").exists())
            self.assertEqual(todo_path.read_text(encoding="utf-8"), "# TODO\n\n- [ ] Keep\n")

            todo_path.write_text("# TODO\n\n- [x] Second\n", encoding="utf-8")
            result = self.run_helper(root, "--date", "2026_08_07")

            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(
                (root / ".ai/todos/2026-08/07.md").read_text(encoding="utf-8"),
                "# TODO\n\n- [x] Second\n",
            )

    def test_same_day_runs_append_to_one_archive_with_one_matching_h1(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = pathlib.Path(temp_dir).resolve()
            todo_path = root / ".ai/TODO.md"
            todo_path.parent.mkdir()
            todo_path.write_text("# TODO\n\n- [x] First\n", encoding="utf-8")

            first = self.run_helper(root, "--date", "2026-07-06")
            todo_path.write_text("# TODO\n\n- [x] Second\n", encoding="utf-8")
            second = self.run_helper(root, "--date", "2026-07-06")

            archive_path = root / ".ai/todos/2026-07/06.md"
            self.assertEqual(first.returncode, 0, first.stderr)
            self.assertEqual(second.returncode, 0, second.stderr)
            self.assertIn(f"Merged: {archive_path}", second.stdout)
            self.assertEqual(
                archive_path.read_text(encoding="utf-8"),
                "# TODO\n\n- [x] First\n\n- [x] Second\n",
            )
            self.assertEqual(list(archive_path.parent.glob("*.md")), [archive_path])

    def test_failed_source_replace_rolls_back_archive_and_allows_retry(self) -> None:
        real_replace = pathlib.Path.replace

        def fail_todo_replace(path: pathlib.Path, target: pathlib.Path) -> pathlib.Path:
            if target.name == "TODO.md":
                raise OSError("injected TODO replacement failure")
            return real_replace(path, target)

        for existing in (None, b"# TODO\r\n\r\n- [x] Earlier task\r\n"):
            with self.subTest(existing=existing), tempfile.TemporaryDirectory() as temp_dir:
                root = pathlib.Path(temp_dir).resolve()
                todo_path = root / ".ai/TODO.md"
                archive_path = root / ".ai/todos/2026-07/06.md"
                archive_path.parent.mkdir(parents=True)
                source = b"# TODO\n\n- [x] Archive once\n- [ ] Keep\n"
                todo_path.write_bytes(source)
                todo_path.chmod(0o640)
                if existing is not None:
                    archive_path.write_bytes(existing)
                    archive_path.chmod(0o604)

                errors = io.StringIO()
                with (
                    patch.object(pathlib.Path, "replace", fail_todo_replace),
                    patch.object(sys, "argv", [str(SCRIPT_PATH), "--root", str(root), "--date", "2026-07-06"]),
                    contextlib.redirect_stderr(errors),
                ):
                    self.assertEqual(archive_todo.main(), 1)

                self.assertIn("injected TODO replacement failure", errors.getvalue())
                self.assertEqual(todo_path.read_bytes(), source)
                if existing is None:
                    self.assertFalse(archive_path.exists())
                else:
                    self.assertEqual(archive_path.read_bytes(), existing)
                    self.assertEqual(stat.S_IMODE(archive_path.stat().st_mode), 0o604)
                self.assertEqual(list(root.rglob(".todo-archive-*")), [])

                retried = self.run_helper(root, "--date", "2026-07-06")
                self.assertEqual(retried.returncode, 0, retried.stderr)
                self.assertEqual(archive_path.read_text().count("- [x] Archive once"), 1)
                self.assertEqual(todo_path.read_text(), "# TODO\n\n- [ ] Keep\n")
                self.assertEqual(stat.S_IMODE(todo_path.stat().st_mode), 0o640)

    def test_failed_source_replace_preserves_a_concurrent_archive_edit(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = pathlib.Path(temp_dir).resolve()
            todo_path = root / ".ai/TODO.md"
            archive_path = root / ".ai/todos/2026-07/06.md"
            todo_path.parent.mkdir()
            todo_path.write_text("- [x] Archive me\n")
            real_replace = pathlib.Path.replace

            def edit_archive_then_fail(path: pathlib.Path, target: pathlib.Path) -> pathlib.Path:
                if target == todo_path:
                    archive_path.write_text("Concurrent archive edit\n")
                    raise OSError("injected TODO replacement failure")
                return real_replace(path, target)

            errors = io.StringIO()
            with (
                patch.object(pathlib.Path, "replace", edit_archive_then_fail),
                patch.object(sys, "argv", [str(SCRIPT_PATH), "--root", str(root), "--date", "2026-07-06"]),
                contextlib.redirect_stderr(errors),
            ):
                self.assertEqual(archive_todo.main(), 1)

            self.assertIn("archive changed after writing", errors.getvalue())
            self.assertEqual(archive_path.read_text(), "Concurrent archive edit\n")
            self.assertEqual(todo_path.read_text(), "- [x] Archive me\n")

    def test_dry_run_renders_merged_archive_without_writing(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = pathlib.Path(temp_dir).resolve()
            todo_path = root / ".ai/TODO.md"
            archive_path = root / ".ai/todos/2026-07/06.md"
            archive_path.parent.mkdir(parents=True)
            archive_path.write_text("# TODO\n\n- [x] First\n", encoding="utf-8")
            source = "# TODO\n\n- [x] Second\n"
            todo_path.write_text(source, encoding="utf-8")

            result = self.run_helper(root, "--date", "2026-07-06", "--dry-run")

            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("NOTE: 06.md exists; this batch will be merged into it.", result.stdout)
            self.assertIn("# TODO\n\n- [x] First\n\n- [x] Second\n", result.stdout)
            self.assertEqual(archive_path.read_text(encoding="utf-8"), "# TODO\n\n- [x] First\n")
            self.assertEqual(todo_path.read_text(encoding="utf-8"), source)

    def test_hint_archives_only_matching_section_subtree(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = pathlib.Path(temp_dir).resolve()
            todo_path = root / ".ai/TODO.md"
            todo_path.parent.mkdir()
            todo_path.write_text(
                "# TODO\n\n## Fixes\n\n- [x] Fix\n\n### Nested\n\n- [x] Nested fix\n\n## Other\n\n- [x] Other done\n",
                encoding="utf-8",
            )

            result = self.run_helper(root, "--hint", "fix", "--date", "2026-07-06")

            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("Section(s): Fixes", result.stdout)
            self.assertEqual(
                (root / ".ai/todos/2026-07/06.md").read_text(encoding="utf-8"),
                "# TODO\n\n## Fixes\n\n- [x] Fix\n\n### Nested\n\n- [x] Nested fix\n",
            )
            self.assertEqual(todo_path.read_text(encoding="utf-8"), "# TODO\n\n## Other\n\n- [x] Other done\n")

    def test_no_checked_tasks_and_unknown_hint_remain_noops(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = pathlib.Path(temp_dir).resolve()
            todo_path = root / ".ai/TODO.md"
            todo_path.parent.mkdir()
            source = "# TODO\n\n## Current\n\n- [ ] Keep\n\n~~~md\n## missing\n- [x] Fenced example\n"
            todo_path.write_text(source, encoding="utf-8")

            no_tasks = self.run_helper(root, "--date", "2026-07-06")
            unknown_hint = self.run_helper(root, "--hint", "missing", "--date", "2026-07-06")

            self.assertEqual(no_tasks.returncode, 0, no_tasks.stderr)
            self.assertIn("No checked tasks found", no_tasks.stdout)
            self.assertEqual(unknown_hint.returncode, 1)
            self.assertIn("Available sections:", unknown_hint.stderr)
            self.assertEqual(todo_path.read_text(encoding="utf-8"), source)
            self.assertFalse((root / ".ai/todos").exists())


class MergeArchiveTests(unittest.TestCase):
    def test_keeps_distinct_leading_h1s(self) -> None:
        merged = archive_todo.merge_archive_text("# Earlier\n\n- [x] First\n", "# TODO\n\n- [x] Second\n")

        self.assertEqual(
            merged,
            "# Earlier\n\n- [x] First\n\n# TODO\n\n- [x] Second\n",
        )


if __name__ == "__main__":
    unittest.main()
