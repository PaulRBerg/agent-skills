# /// script
# requires-python = ">=3.14"
# dependencies = []
# ///
from __future__ import annotations

import contextlib
import importlib.util
import json
import os
import re
import sqlite3
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from compression import zstd

REPO_ROOT = Path(__file__).resolve().parents[2]
SCRIPT = REPO_ROOT / "skills" / "project-relocate" / "scripts" / "project-relocate.py"
SPEC = importlib.util.spec_from_file_location("project_relocate", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
HELPER = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = HELPER
with patch.object(sys, "path", [str(SCRIPT.parent), *sys.path]):
    SPEC.loader.exec_module(HELPER)

THREAD_ID = "01953a84-42ea-7ae2-a6ad-22ec7dca7000"
OTHER_THREAD_ID = "01953a84-42ea-7ae2-a6ad-22ec7dca7001"


class ProjectRelocateTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory(prefix="project.relocate_")
        self.root = Path(self.temp.name)
        self.repo = self.root / "old-repo"
        self.repo.mkdir()
        subprocess.run(["git", "init", "-q", "-b", "main"], cwd=self.repo, check=True)
        subprocess.run(["git", "config", "user.name", "Test"], cwd=self.repo, check=True)
        subprocess.run(["git", "config", "user.email", "test@example.com"], cwd=self.repo, check=True)
        (self.repo / "README.md").write_text("old-repo\n", encoding="utf-8")
        subprocess.run(["git", "add", "README.md"], cwd=self.repo, check=True)
        subprocess.run(["git", "commit", "-qm", "init"], cwd=self.repo, check=True)
        subprocess.run(
            ["git", "remote", "add", "origin", "git@github.com:owner/old-repo.git"],
            cwd=self.repo,
            check=True,
        )
        self.bin = self.root / "bin"
        self.bin.mkdir()
        gh = self.bin / "gh"
        gh.write_text(
            "#!/bin/sh\n"
            'if [ "$1 $2 $3" = "repo view --json" ]; then\n'
            '  printf \'%s\\n\' \'{"nameWithOwner":"owner/old-repo","sshUrl":"git@github.com:owner/old-repo.git","url":"https://github.com/owner/old-repo"}\'\n'
            "  exit 0\n"
            "fi\n"
            'printf \'%s\\n\' "$*" >> "$HOME/gh-writes"\n',
            encoding="utf-8",
        )
        gh.chmod(gh.stat().st_mode | stat.S_IXUSR)
        self.env = os.environ | {
            "HOME": str(self.root / "home"),
            "PATH": f"{self.bin}:{os.environ['PATH']}",
        }
        self.env.pop("CLAUDE_CONFIG_DIR", None)
        self.env.pop("CLAUDE_CODE_PROJECT_DIR_NAME", None)
        self.env.pop("CODEX_HOME", None)
        Path(self.env["HOME"]).mkdir()

    def tearDown(self) -> None:
        self.temp.cleanup()

    def run_script(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, str(SCRIPT), *args],
            cwd=self.repo,
            env=self.env,
            text=True,
            capture_output=True,
            check=False,
        )

    def write_rollout(self, path: Path, cwd: Path, thread_id: str = THREAD_ID) -> bytes:
        header = {"type": "session_meta", "payload": {"id": thread_id, "cwd": str(cwd)}}
        message = {"type": "response_item", "payload": {"text": f"Worked in {self.repo.resolve()}"}}
        data = "".join(json.dumps(record) + "\n" for record in (header, message)).encode()
        if path.suffix == ".zst":
            data = zstd.compress(data)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        return data

    def test_dry_run_has_no_mutations(self) -> None:
        before = subprocess.run(
            ["git", "status", "--short"], cwd=self.repo, text=True, capture_output=True, check=True
        ).stdout
        result = self.run_script("new-repo", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertFalse(report["non_git"])
        self.assertEqual(report["confirmation_token"], "owner/old-repo->owner/new-repo")
        self.assertTrue(self.repo.exists())
        self.assertFalse((self.root / "new-repo").exists())
        self.assertFalse((Path(self.env["HOME"]) / "gh-writes").exists())
        after = subprocess.run(
            ["git", "status", "--short"], cwd=self.repo, text=True, capture_output=True, check=True
        ).stdout
        self.assertEqual(after, before)

    def test_plain_project_rename_preserves_excluded_files_and_skips_git(self) -> None:
        self.repo = self.root / "notes"
        self.repo.mkdir()
        (self.repo / "README.md").write_text(f"# notes\n{self.repo.resolve()}\n")
        excluded = ["TODO.md", "PROMPT.md", ".cache/log", "dist/info", "node_modules/info"]
        for name in excluded:
            path = self.repo / name
            path.parent.mkdir(exist_ok=True)
            path.write_text("notes\n")
        external = self.root / "external"
        external.write_text("notes\n")
        (self.repo / "link").symlink_to(external)
        (self.repo / "binary").write_bytes(b"notes\n\0")
        self.env["PATH"] = ""
        result = self.run_script("journal", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertTrue(report["non_git"])
        self.assertTrue(report["local_only"])
        self.assertFalse(report["rename_github"])
        self.assertEqual(report["confirmation_token"], "local:notes->journal")
        self.assertEqual(
            report["mutations"][-1]["files"], [{"path": str(self.repo.resolve() / "README.md"), "occurrences": 2}]
        )
        self.assertEqual(self.run_script("journal", "--apply", "--confirm", "wrong").returncode, 64)
        result = self.run_script("journal", "--apply", "--confirm", report["confirmation_token"])
        self.assertEqual(result.returncode, 0, result.stderr)
        applied = json.loads(result.stdout)
        self.assertTrue(applied["non_git"])
        self.assertTrue(applied["local_only"])
        target = self.root / "journal"
        self.assertEqual((target / "README.md").read_text(), f"# journal\n{target.resolve()}\n")
        for name in excluded:
            self.assertEqual((target / name).read_text(), "notes\n")
        self.assertTrue((target / "link").is_symlink())
        self.assertEqual(external.read_text(), "notes\n")
        self.assertEqual((target / "binary").read_bytes(), b"notes\n\0")

    def test_plain_project_move_updates_paths_and_codex_resume(self) -> None:
        source = self.root.resolve() / "notes"
        source.mkdir()
        target = self.root.resolve() / "archive" / "notes"
        (source / "index").write_text(f"notes\n{source}/file\n")
        rollout = Path(self.env["HOME"]) / ".codex/sessions/rollout-test.jsonl"
        history = self.write_rollout(rollout, source)
        result = self.run_script(str(source), str(target), "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertTrue(report["non_git"])
        self.assertEqual(report["confirmation_token"], f"move:{source}->{target}")
        self.assertFalse(target.parent.exists())
        result = self.run_script(str(source), str(target), "--apply", "--confirm", report["confirmation_token"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse(source.exists())
        self.assertEqual((target / "index").read_text(), f"notes\n{target}/file\n")
        self.assertEqual(rollout.read_bytes(), history)
        self.assertIn(THREAD_ID, json.loads(result.stdout)["codex_resume"])

    def test_plain_project_rejects_git_metadata_and_unsafe_paths(self) -> None:
        source = self.root / "notes"
        source.mkdir()
        link = self.root / "alias"
        link.symlink_to(source)
        target = self.root / "archive" / "notes"
        subdir = self.repo / "notes"
        subdir.mkdir()
        for start, end in (
            (subdir, target),
            (link, target),
            (source, self.repo / "archive" / "notes"),
            (source, source / "notes"),
            (source, self.root / "other"),
            (source, self.root / "missing" / ".." / "notes"),
        ):
            with self.subTest(start=start, end=end):
                result = self.run_script(str(start), str(end), "--dry-run")
                self.assertEqual(result.returncode, 64, result.stderr)
        marker = source / ".git"
        marker.write_text("gitdir: ../missing\n")
        self.assertEqual(self.run_script(str(source), str(target), "--dry-run").returncode, 64)
        marker.unlink()
        marker.mkdir()
        self.assertEqual(self.run_script(str(source), str(target), "--dry-run").returncode, 64)
        marker.rmdir()
        nested = source / ".cache" / "nested"
        nested.mkdir(parents=True)
        subprocess.run(["git", "init", "-q"], cwd=nested, check=True)
        for flags in ([], ["--include-local-state"]):
            result = self.run_script(str(source), str(target), "--dry-run", *flags)
            self.assertEqual(result.returncode, 64)
            self.assertIn("nested", result.stderr)
        self.assertFalse(target.parent.exists())

    def test_apply_rejects_missing_confirmation(self) -> None:
        result = self.run_script("new-repo", "--apply")
        self.assertEqual(result.returncode, 64)
        self.assertIn("--confirm", result.stderr)
        self.assertFalse((Path(self.env["HOME"]) / "gh-writes").exists())

    def test_same_name_move_previews_then_preserves_remote_and_updates_paths(self) -> None:
        old_path = str(self.repo.resolve())
        destination = self.root / "work" / "apps" / "old-repo"
        new_path = str(destination.resolve())
        readme = self.repo / "README.md"
        readme.write_text(f"old-repo\n{old_path}/src\n", encoding="utf-8")
        subprocess.run(["git", "commit", "-qam", "path fixture"], cwd=self.repo, check=True)
        claude = Path(self.env["HOME"]) / ".claude" / "projects"
        project = claude / re.sub(r"[^A-Za-z0-9]", "-", old_path)
        project.mkdir(parents=True)
        (project / "session.jsonl").write_text(json.dumps({"cwd": old_path}), encoding="utf-8")
        result = self.run_script(old_path, str(destination), "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertFalse(report["rename_github"])
        self.assertEqual(report["old_repo"], report["new_repo"])
        self.assertEqual(report["old_remote"], report["new_remote"])
        self.assertEqual(report["confirmation_token"], f"move:{old_path}->{new_path}")
        parents = [m["path"] for m in report["mutations"] if m["kind"] == "create-parent"]
        self.assertEqual(parents, [str(destination.parent.parent.resolve()), str(destination.parent.resolve())])
        self.assertFalse(destination.parent.parent.exists())
        self.assertEqual(readme.read_text(), f"old-repo\n{old_path}/src\n")
        self.assertTrue(project.exists())

        result = self.run_script(old_path, str(destination), "--apply", "--confirm", report["confirmation_token"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse(self.repo.exists())
        self.assertEqual((destination / "README.md").read_text(), f"old-repo\n{new_path}/src\n")
        moved_project = claude / re.sub(r"[^A-Za-z0-9]", "-", new_path)
        self.assertEqual(json.loads((moved_project / "session.jsonl").read_text())["cwd"], new_path)
        remote = subprocess.run(
            ["git", "remote", "get-url", "origin"], cwd=destination, text=True, capture_output=True, check=True
        )
        self.assertEqual(remote.stdout.strip(), "git@github.com:owner/old-repo.git")
        self.assertFalse((Path(self.env["HOME"]) / "gh-writes").exists())

    def test_local_move_changes_only_paths_with_different_folder_names(self) -> None:
        source = self.repo.resolve()
        destination = source.parent / "work" / "new-folder"
        args = (str(source), str(destination), "--local-move")
        identity = (
            'old-repo\n# old-repo\nname = "old-repo"\n{"name":"old-repo"}\n'
            "https://github.com/owner/old-repo\ngit@github.com:owner/old-repo.git\n"
            f"{source}-private/src\n"
        )
        (source / "README.md").write_text(identity + f"{source}/src\n")
        subprocess.run(["git", "commit", "-qam", "path fixture"], cwd=source, check=True)
        trace = source.parent / "git-trace"
        self.env["GIT_TRACE"] = str(trace)
        result = self.run_script(*args, "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertFalse(report["rename_github"])
        self.assertEqual(report["new_repo"], "owner/old-repo")
        self.assertEqual(report["new_remote"], "git@github.com:owner/old-repo.git")
        self.assertEqual(report["confirmation_token"], f"move:{source}->{destination}")
        self.assertFalse(destination.parent.exists())

        wrong = self.run_script(*args, "--apply", "--confirm", "owner/old-repo->owner/new-folder")
        self.assertEqual(wrong.returncode, 64)
        self.assertFalse(destination.parent.exists())
        result = self.run_script(*args, "--apply", "--confirm", report["confirmation_token"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((destination / "README.md").read_text(), identity + f"{destination}/src\n")
        self.assertFalse((Path(self.env["HOME"]) / "gh-writes").exists())
        self.repo = destination
        subprocess.run(["git", "commit", "-qam", "moved paths"], cwd=destination, check=True)
        rename = self.run_script("new-repo", "--dry-run")
        self.assertEqual(rename.returncode, 64)
        self.assertIn("repo/folder mismatch", rename.stderr)
        reverse = (str(destination), str(source), "--local-move")
        result = self.run_script(*reverse, "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report["new_repo"], "owner/old-repo")
        result = self.run_script(*reverse, "--apply", "--confirm", report["confirmation_token"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["repo"], "owner/old-repo")
        self.assertEqual((source / "README.md").read_text(), identity + f"{source}/src\n")
        self.assertFalse((Path(self.env["HOME"]) / "gh-writes").exists())
        self.assertIn("remote get-url origin", trace.read_text())
        self.assertNotIn("remote set-url", trace.read_text())

    def test_local_move_requires_two_paths_with_different_folder_names(self) -> None:
        for args in (("new-folder",), (str(self.repo), str(self.root / "work" / "old-repo"))):
            with self.subTest(args=args):
                result = self.run_script(*args, "--local-move", "--dry-run")
                self.assertEqual(result.returncode, 64)
                self.assertIn("--local-move requires", result.stderr)

    def test_move_rejects_dirty_tree_and_wrong_confirmation(self) -> None:
        destination = self.root / "work" / "old-repo"
        result = self.run_script(str(self.repo), str(destination), "--apply", "--confirm", "wrong")
        self.assertEqual(result.returncode, 64)
        (self.repo / "untracked").write_text("keep")
        result = self.run_script(str(self.repo), str(destination), "--dry-run")
        self.assertEqual(result.returncode, 64)
        self.assertIn("working tree is not clean", result.stderr)
        self.assertFalse(destination.parent.exists())

    def test_move_rejects_invalid_targets(self) -> None:
        symlink = self.root / "work" / "old-repo"
        symlink.parent.mkdir()
        symlink.symlink_to(self.root / "missing")
        for target in (self.repo, self.repo / "old-repo", self.root / "other-name", symlink):
            with self.subTest(target=target):
                result = self.run_script(str(self.repo), str(target), "--dry-run")
                self.assertEqual(result.returncode, 64)
                self.assertTrue(self.repo.exists())

    def test_move_without_remotes_does_not_require_github(self) -> None:
        subprocess.run(["git", "remote", "remove", "origin"], cwd=self.repo, check=True)
        destination = self.root / "work" / "old-repo"
        result = self.run_script(str(self.repo), str(destination), "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertTrue(report["local_only"])
        self.assertEqual(report["mutations"][-1]["files"], [])
        result = self.run_script(str(self.repo), str(destination), "--apply", "--confirm", report["confirmation_token"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((destination / "README.md").read_text(), "old-repo\n")

    def test_apply_preserves_existing_sibling_temp_path(self) -> None:
        sibling = self.repo / ".README.md.project-relocate.tmp"
        sibling.write_text("keep this file\n")
        subprocess.run(["git", "add", sibling.name], cwd=self.repo, check=True)
        subprocess.run(["git", "commit", "-qm", "sibling fixture"], cwd=self.repo, check=True)

        result = self.run_script("new-repo", "--apply", "--confirm", "owner/old-repo->owner/new-repo")

        self.assertEqual(result.returncode, 0, result.stderr)
        destination = self.root / "new-repo"
        self.assertEqual((destination / sibling.name).read_text(), "keep this file\n")
        self.assertEqual((destination / "README.md").read_text(), "new-repo\n")

    def test_move_failure_restores_source_and_removes_created_parents(self) -> None:
        subprocess.run(["git", "remote", "remove", "origin"], cwd=self.repo, check=True)
        destination = self.root / "work" / "apps" / "old-repo"
        readme = self.repo / "README.md"
        old_text = str(self.repo.resolve()) + "\n"
        readme.write_text(old_text)
        subprocess.run(["git", "commit", "-qam", "path fixture"], cwd=self.repo, check=True)
        with patch.dict(os.environ, self.env, clear=True):
            plan = HELPER.preflight(str(self.repo), str(destination))
        with (
            patch.object(HELPER.tempfile, "tempdir", self.root),
            patch.object(HELPER.os, "replace", side_effect=OSError("injected write failure")),
            self.assertRaisesRegex(HELPER.RenameError, "rollback completed"),
        ):
            HELPER.apply(plan)
        self.assertEqual(readme.read_text(), old_text)
        self.assertFalse(destination.parent.parent.exists())
        self.assertEqual(list(self.root.glob("project-relocate-rollback-*")), [])
        status = subprocess.run(
            ["git", "status", "--porcelain"], cwd=self.repo, text=True, capture_output=True, check=True
        )
        self.assertEqual(status.stdout, "")

    def test_rename_cleans_backups_only_after_origin_is_restored(self) -> None:
        extra = self.repo / "zzz.md"
        extra.write_text("old-repo\n")
        subprocess.run(["git", "add", extra.name], cwd=self.repo, check=True)
        subprocess.run(["git", "commit", "-qm", "second replacement fixture"], cwd=self.repo, check=True)
        with patch.dict(os.environ, self.env, clear=True), contextlib.chdir(self.repo):
            plan = HELPER.preflight("new-repo")
        real_replace = os.replace
        real_run = HELPER.run

        def fail_second_replacement(source: Path, target: Path) -> None:
            if target.name == extra.name:
                raise OSError("injected write failure")
            real_replace(source, target)

        def fail_origin_restore(*args: str, cwd: Path | None = None) -> str:
            if args == ("git", "remote", "set-url", "origin", plan["old_remote"]):
                raise HELPER.RenameError("injected origin failure")
            return real_run(*args, cwd=cwd)

        for fail_origin in (False, True):
            with self.subTest(fail_origin=fail_origin):
                with (
                    patch.dict(os.environ, self.env, clear=True),
                    patch.object(HELPER.tempfile, "tempdir", self.root),
                    patch.object(HELPER.os, "replace", side_effect=fail_second_replacement),
                    patch.object(HELPER, "run", side_effect=fail_origin_restore if fail_origin else real_run),
                    self.assertRaises(HELPER.RenameError) as failure,
                ):
                    HELPER.apply(plan)

                self.assertEqual((self.repo / "README.md").read_text(), "old-repo\n")
                self.assertEqual(list(self.repo.glob(".project-relocate-*")), [])
                backup_dirs = list(self.root.glob("project-relocate-rollback-*"))
                origin = real_run("git", "remote", "get-url", "origin", cwd=self.repo)
                if fail_origin:
                    self.assertIn("rollback incomplete: restore origin", str(failure.exception))
                    self.assertEqual(len(backup_dirs), 1)
                    self.assertIn(f"Backups retained at {backup_dirs[0]}", str(failure.exception))
                    self.assertEqual((backup_dirs[0] / "0").read_text(), "old-repo\n")
                    self.assertEqual(origin, plan["new_remote"])
                else:
                    self.assertIn("rollback completed", str(failure.exception))
                    self.assertEqual(backup_dirs, [])
                    self.assertEqual(origin, plan["old_remote"])

    def test_rename_restores_origin_at_destination_if_source_becomes_occupied(self) -> None:
        with patch.dict(os.environ, self.env, clear=True), contextlib.chdir(self.repo):
            plan = HELPER.preflight("new-repo")

        def occupy_source_and_fail(source: Path, target: Path) -> None:
            self.repo.mkdir()
            (self.repo / "keep").touch()
            raise OSError("injected write failure")

        with (
            patch.dict(os.environ, self.env, clear=True),
            patch.object(HELPER.tempfile, "tempdir", self.root),
            patch.object(HELPER.os, "replace", side_effect=occupy_source_and_fail),
            self.assertRaisesRegex(HELPER.RenameError, "rollback incomplete: restore repository folder"),
        ):
            HELPER.apply(plan)

        self.assertTrue((self.repo / "keep").is_file())
        self.assertEqual(HELPER.run("git", "remote", "get-url", "origin", cwd=plan["new_root"]), plan["old_remote"])

    def test_claude_move_failure_restores_files_in_place(self) -> None:
        subprocess.run(["git", "remote", "remove", "origin"], cwd=self.repo, check=True)
        old_path = str(self.repo.resolve())
        claude = Path(self.env["HOME"]) / ".claude" / "projects"
        project = claude / re.sub(r"[^A-Za-z0-9]", "-", old_path)
        project.mkdir(parents=True)
        (project / "session.jsonl").write_text(json.dumps({"cwd": old_path}), encoding="utf-8")
        with patch.dict(os.environ, self.env, clear=True), contextlib.chdir(self.repo):
            plan = HELPER.preflight("new-repo")
        real_rename = Path.rename

        def fail_claude_move(path: Path, target: Path) -> Path:
            if path == plan["old_claude"]:
                raise OSError("injected Claude move failure")
            return real_rename(path, target)

        with (
            patch.object(HELPER.Path, "rename", fail_claude_move),
            self.assertRaisesRegex(HELPER.RenameError, "rollback completed"),
        ):
            HELPER.apply(plan)
        self.assertTrue(self.repo.exists())
        self.assertEqual(json.loads((project / "session.jsonl").read_text())["cwd"], old_path)
        self.assertFalse(plan["new_claude"].exists())

    def test_default_preview_excludes_ignored_native_build_output(self) -> None:
        ignored = self.repo / "apps" / "mobile" / "ios" / "Pods" / "config.txt"
        ignored.parent.mkdir(parents=True)
        ignored.write_text(str(self.repo.resolve()))
        (self.repo / ".gitignore").write_text("apps/mobile/ios/\n")
        subprocess.run(["git", "add", ".gitignore"], cwd=self.repo, check=True)
        subprocess.run(["git", "commit", "-qm", "ignore native output"], cwd=self.repo, check=True)
        destination = self.root / "work" / "old-repo"
        result = self.run_script(str(self.repo), str(destination), "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["mutations"][-1]["files"], [])
        result = self.run_script(str(self.repo), str(destination), "--dry-run", "--include-local-state")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            json.loads(result.stdout)["mutations"][-1]["files"],
            [
                {"path": str(ignored.resolve()), "occurrences": 1},
            ],
        )

    def test_preview_and_apply_preserve_protected_and_external_files(self) -> None:
        notes = self.repo / ".ai"
        notes.mkdir()
        for name in ("PROMPT.md", "TODO.md"):
            (notes / name).write_text("old-repo\n", encoding="utf-8")
        external = self.root / "external.md"
        external.write_text("old-repo\n", encoding="utf-8")
        (self.repo / "linked.md").symlink_to(external)
        (self.repo / "linked-dir").symlink_to(notes, target_is_directory=True)
        subprocess.run(["git", "add", "-f", ".ai", "linked.md", "linked-dir"], cwd=self.repo, check=True)
        subprocess.run(["git", "commit", "-qm", "fixtures"], cwd=self.repo, check=True)
        generated = self.repo / ".git" / "generated.md"
        generated.write_text("old-repo\n", encoding="utf-8")
        for directory in (".venv", ".cache"):
            excluded = self.repo / directory
            excluded.mkdir()
            (excluded / "generated.txt").write_text("old-repo\n", encoding="utf-8")
        (self.repo / ".git" / "info" / "exclude").write_text(".venv/\n.cache/\n", encoding="utf-8")

        result = self.run_script("new-repo", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        replacements = json.loads(result.stdout)["mutations"][-1]["files"]
        self.assertEqual(replacements, [{"path": str((self.repo / "README.md").resolve()), "occurrences": 1}])

        result = self.run_script("new-repo", "--apply", "--confirm", "owner/old-repo->owner/new-repo")
        self.assertEqual(result.returncode, 0, result.stderr)
        renamed = self.root / "new-repo"
        self.assertEqual((renamed / "README.md").read_text(), "new-repo\n")
        for name in ("PROMPT.md", "TODO.md"):
            self.assertEqual((renamed / ".ai" / name).read_text(), "old-repo\n")
        self.assertEqual((renamed / ".git" / "generated.md").read_text(), "old-repo\n")
        self.assertTrue((renamed / "linked.md").is_symlink())
        self.assertTrue((renamed / "linked-dir").is_symlink())
        self.assertEqual(external.read_text(), "old-repo\n")
        for directory in (".venv", ".cache"):
            self.assertEqual((renamed / directory / "generated.txt").read_text(), "old-repo\n")

    def test_local_only_repo_skips_github_and_origin(self) -> None:
        subprocess.run(["git", "remote", "remove", "origin"], cwd=self.repo, check=True)
        result = self.run_script("new-repo", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertTrue(report["local_only"])
        self.assertEqual(report["confirmation_token"], "local:old-repo->new-repo")
        kinds = [mutation["kind"] for mutation in report["mutations"]]
        self.assertNotIn("github-rename", kinds)
        self.assertNotIn("origin", kinds)
        result = self.run_script("new-repo", "--apply", "--confirm", "local:old-repo->new-repo")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.root / "new-repo" / "README.md").read_text(), "new-repo\n")
        self.assertFalse((Path(self.env["HOME"]) / "gh-writes").exists())

    def test_rename_preserves_imports_prose_and_command_selectors(self) -> None:
        subprocess.run(["git", "remote", "remove", "origin"], cwd=self.repo, check=True)
        self.repo = self.repo.rename(self.root / "quantum")
        old_path = str(self.repo.resolve())
        readme = self.repo / "README.md"
        readme.write_text(f"# quantum\nA quantum system.\n`just run 1 quantum_algorithm`\n{old_path}/src\n")
        source = self.repo / "example.py"
        source.write_text('from qiskit.quantum_info import Statevector\nprint("quantum")\n')
        manifest = self.repo / "pyproject.toml"
        manifest.write_text('[project]\nname = "quantum"\ndescription = "quantum mechanics"\n')
        subprocess.run(["git", "add", "README.md", "example.py", "pyproject.toml"], cwd=self.repo, check=True)
        subprocess.run(["git", "commit", "-qm", "quantum fixture"], cwd=self.repo, check=True)

        result = self.run_script("emergent-qiskit", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(
            report["mutations"][-1]["files"],
            [{"path": str(readme.resolve()), "occurrences": 2}, {"path": str(manifest.resolve()), "occurrences": 1}],
        )
        result = self.run_script("emergent-qiskit", "--apply", "--confirm", report["confirmation_token"])
        self.assertEqual(result.returncode, 0, result.stderr)
        renamed = self.root / "emergent-qiskit"
        self.assertEqual(
            (renamed / "README.md").read_text(),
            f"# emergent-qiskit\nA quantum system.\n`just run 1 quantum_algorithm`\n{renamed.resolve()}/src\n",
        )
        self.assertEqual(
            (renamed / "example.py").read_text(), 'from qiskit.quantum_info import Statevector\nprint("quantum")\n'
        )
        self.assertEqual(
            (renamed / "pyproject.toml").read_text(),
            '[project]\nname = "emergent-qiskit"\ndescription = "quantum mechanics"\n',
        )

    def test_rename_updates_only_matching_github_identity(self) -> None:
        readme = self.repo / "README.md"
        before = (
            "https://github.com/owner/old-repo/issues\n"
            "git@github.com:owner/old-repo.git\n"
            "https://github.com/owner/old-repo-other\n"
            "https://github.com/other/old-repo\n"
        )
        readme.write_text(before)
        subprocess.run(["git", "commit", "-qam", "URL fixture"], cwd=self.repo, check=True)
        result = self.run_script("new-repo", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            json.loads(result.stdout)["mutations"][-1]["files"], [{"path": str(readme.resolve()), "occurrences": 2}]
        )
        result = self.run_script("new-repo", "--apply", "--confirm", "owner/old-repo->owner/new-repo")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            (self.root / "new-repo" / "README.md").read_text(),
            before.replace("owner/old-repo/issues", "owner/new-repo/issues").replace(
                "owner/old-repo.git", "owner/new-repo.git"
            ),
        )

    def test_compressed_rollout_activates_continuity_without_rewriting_history(self) -> None:
        codex = self.root / "custom-codex"
        codex.mkdir()
        self.env["CODEX_HOME"] = str(codex)
        config = codex / "config.toml"
        old_path = str(self.repo.resolve())
        config.write_text(f'project = "{old_path}"\nother = "old-repo"\n', encoding="utf-8")
        result = self.run_script("new-repo", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report["codex_resume"], {})
        self.assertEqual(len(report["mutations"][-1]["files"]), 1)

        session = codex / "sessions" / "2026" / "rollout-compressed.jsonl.zst"
        (self.repo / "src").mkdir()
        before = self.write_rollout(session, self.repo.resolve() / "src")
        new_root = (self.root / "new-repo").resolve()
        expected = {THREAD_ID: [str(new_root / "src")]}
        result = self.run_script("new-repo", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        files = report["mutations"][-1]["files"]
        self.assertEqual(report["codex_resume"], expected)
        self.assertIn({"path": str(config.resolve()), "occurrences": 1}, files)
        self.assertEqual(len(files), 2)
        self.assertEqual(session.read_bytes(), before)
        result = self.run_script("new-repo", "--apply", "--confirm", "owner/old-repo->owner/new-repo")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["codex_resume"], expected)
        self.assertEqual(config.read_text(), f'project = "{new_root}"\nother = "old-repo"\n')
        self.assertEqual(session.read_bytes(), before)

    def test_move_after_rename_preserves_codex_only_continuity(self) -> None:
        original = self.repo.resolve()
        destination = original / "new-repo"
        subprocess.run(["git", "remote", "remove", "origin"], cwd=original, check=True)
        codex = Path(self.env["HOME"]) / ".codex"
        session = codex / "sessions" / "before.jsonl.zst"
        (original / "src").mkdir()
        before = self.write_rollout(session, original / "src")
        config = codex / "config.toml"
        config.write_text(f'project = "{original}"\n')
        reference = Path(self.env["HOME"]) / ".claude" / "projects" / "other" / "session.jsonl"
        reference.parent.mkdir(parents=True)
        reference.write_text(json.dumps({"text": f"{original}/src"}))
        result = self.run_script("new-repo", "--apply", "--confirm", "local:old-repo->new-repo")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.repo = Path(json.loads(result.stdout)["root"])
        subprocess.run(["git", "commit", "-qam", "rename"], cwd=self.repo, check=True)
        move = (str(self.repo), str(destination))
        normal = json.loads(self.run_script(*move, "--dry-run").stdout)
        self.assertEqual(normal["codex_resume"], {})
        args = (*move, "--renamed-from", str(original))
        preview = self.run_script(*args, "--dry-run")
        self.assertEqual(preview.returncode, 0, preview.stderr)
        plan = json.loads(preview.stdout)
        self.assertEqual(plan["confirmation_token"], f"move:{original}->{self.repo}->{destination}")
        expected = {THREAD_ID: [str(destination / "src")]}
        self.assertEqual(plan["codex_resume"], expected)
        self.assertEqual(self.run_script(*args, "--apply", "--confirm", normal["confirmation_token"]).returncode, 64)
        self.assertEqual(config.read_text(), f'project = "{self.repo}"\n')
        self.assertFalse(original.exists())
        result = self.run_script(*args, "--apply", "--confirm", plan["confirmation_token"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["codex_resume"], expected)
        self.assertEqual(config.read_text(), f'project = "{destination}"\n')
        self.assertEqual(json.loads(reference.read_text())["text"], f"{destination}/src")
        self.assertEqual(session.read_bytes(), before)

    def test_renamed_from_requires_a_move_and_a_vacated_sibling(self) -> None:
        root = self.repo.resolve().parent
        link = root / "dangling"
        link.symlink_to(root / "absent")
        move = (str(self.repo), str(root / "work" / self.repo.name))
        for args, previous in [
            (("new-repo",), root / "before"),
            (move, root / "bin"),
            (move, link),
            (move, root / "elsewhere" / "before"),
        ]:
            with self.subTest(previous=previous):
                result = self.run_script(*args, "--renamed-from", str(previous), "--dry-run")
                self.assertEqual(result.returncode, 64)
                self.assertIn("--renamed-from", result.stderr)

    def test_resume_reports_stable_ids_and_destination_cwds_for_same_name_move(self) -> None:
        sessions = Path(self.env["HOME"]) / ".codex" / "sessions"
        source = self.repo.resolve()
        (source / "src").mkdir()
        (source / "docs with spaces").mkdir()
        plain = sessions / f"{THREAD_ID}_fixture-revision.jsonl"
        before = self.write_rollout(plain, source)
        first_message = before.index(b"\n") + 1
        duplicate = sessions / "rollout-duplicate.jsonl.zst"
        other_revision = sessions / f"{THREAD_ID}_other-revision.jsonl"
        other = sessions / "rollout-other.jsonl"
        snapshots = {
            duplicate: self.write_rollout(duplicate, source),
            other_revision: self.write_rollout(other_revision, source / "src"),
            other: self.write_rollout(other, source / "docs with spaces", OTHER_THREAD_ID),
        }
        destination = (self.root / "path with spaces" / source.name).resolve()
        expected = {
            THREAD_ID: [str(destination), str(destination / "src")],
            OTHER_THREAD_ID: [str(destination / "docs with spaces")],
        }
        result = self.run_script(str(source), str(destination), "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report["codex_resume"], expected)
        result = self.run_script(str(source), str(destination), "--apply", "--confirm", report["confirmation_token"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["codex_resume"], expected)
        self.assertEqual(plain.read_bytes(), before)
        with plain.open("rb") as stream:
            stream.seek(first_message)
            self.assertEqual(stream.readline(), before[first_message:])
        for path, original in snapshots.items():
            self.assertEqual(path.read_bytes(), original)

    def continuity_fixture(self) -> tuple[Path, Path]:
        codex = self.root / "prefilter-codex"
        project = Path(self.env["HOME"]) / ".claude" / "projects" / "example-project"
        project.mkdir(parents=True)
        codex.mkdir()
        old_root = self.repo.resolve()
        needle = str(old_root)
        (project / "hit.jsonl").write_text(f"{needle}\n{needle}/src\n", encoding="utf-8")
        (project / ".hidden.jsonl").write_text(needle, encoding="utf-8")
        (project / "miss.jsonl").write_text("unrelated\n", encoding="utf-8")
        (project / "binary.bin").write_bytes(b"\0" + needle.encode())
        (project / "link.jsonl").symlink_to(project / "hit.jsonl")
        (codex / "config.toml").write_text(f'project = "{needle}"\n', encoding="utf-8")
        return codex, old_root

    def test_path_replacements_preserve_sibling_repositories(self) -> None:
        old_path = str(self.repo.resolve())
        paths = [
            old_path,
            old_path + "/src",
            *(old_path + suffix for suffix in ("-qiskit", "_extra", ".git", ".other")),
        ]
        before = json.dumps(paths) + "\n"
        (self.repo / "README.md").write_text(before)
        subprocess.run(["git", "commit", "-qam", "path boundary fixture"], cwd=self.repo, check=True)
        codex = Path(self.env["HOME"]) / ".codex"
        sessions = codex / "sessions"
        sessions.mkdir(parents=True)
        session = sessions / "session.jsonl"
        session_bytes = self.write_rollout(session, self.repo.resolve())
        config = codex / "config.toml"
        config.write_text("paths = " + before)
        claude = Path(self.env["HOME"]) / ".claude" / "projects" / "another-project"
        claude.mkdir(parents=True)
        claude_session = claude / "session.jsonl"
        claude_session.write_text(before)

        result = self.run_script("new-repo", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(len(report["mutations"][-1]["files"]), 3)
        self.assertEqual({item["occurrences"] for item in report["mutations"][-1]["files"]}, {2})
        result = self.run_script("new-repo", "--apply", "--confirm", report["confirmation_token"])
        self.assertEqual(result.returncode, 0, result.stderr)
        renamed = self.root / "new-repo"
        after = json.dumps([str(renamed.resolve()), str(renamed.resolve()) + "/src", *paths[2:]]) + "\n"
        self.assertEqual((renamed / "README.md").read_text(), after)
        self.assertEqual(session.read_bytes(), session_bytes)
        self.assertEqual(config.read_text(), "paths = " + after)
        self.assertEqual(claude_session.read_text(), after)

    def test_desktop_settings_move_without_transcripts(self) -> None:
        source = self.repo.resolve()
        destination = source.with_name("new-folder")
        args = (str(source), str(destination), "--local-move")
        codex = source.parent / "custom-codex"
        self.env["CODEX_HOME"] = str(codex)
        codex.mkdir()
        settings = codex / ".codex-global-state.json"
        original = json.dumps({"active-workspace-roots": [str(source)]})
        settings.write_text(original)
        config = codex / "config.toml"
        config.write_text(f'project = "{source}"')
        summary = [{"path": str(settings), "occurrences": 1}]

        result = self.run_script(*args, "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report["codex_resume"], {})
        self.assertEqual(report["codex_desktop"], summary)
        self.assertEqual(settings.read_text(), original)
        result = self.run_script(*args, "--apply", "--confirm", report["confirmation_token"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["codex_desktop"], summary)
        self.assertEqual(json.loads(settings.read_text())["active-workspace-roots"], [str(destination)])
        self.assertEqual(config.read_text(), f'project = "{source}"')

    def test_desktop_commit_failure_rolls_back_folder_and_replacements(self) -> None:
        source = self.repo.resolve()
        destination = source.parent / "work" / source.name
        readme = source / "README.md"
        readme.write_text(str(source))
        subprocess.run(["git", "commit", "-qam", "path fixture"], cwd=source, check=True)
        with patch.dict(os.environ, self.env, clear=True):
            plan = HELPER.preflight(str(source), str(destination))

        @contextlib.contextmanager
        def fail_commit():
            yield
            self.assertEqual((destination / "README.md").read_text(), str(destination))
            raise HELPER.DesktopError("injected Desktop commit failure")

        with (
            patch.object(type(plan["desktop"]), "transaction", return_value=fail_commit()),
            self.assertRaisesRegex(HELPER.RenameError, "injected Desktop commit failure; rollback completed"),
        ):
            HELPER.apply(plan)
        self.assertEqual(readme.read_text(), str(source))
        self.assertFalse(destination.parent.exists())

    def test_only_active_rollout_workspaces_activate_continuity(self) -> None:
        codex = Path(self.env["HOME"]) / ".codex"
        sessions = codex / "sessions"
        source = self.repo.resolve()
        self.write_rollout(sessions / "rollout-sibling.jsonl", source.with_name(source.name + "-sibling"))
        self.write_rollout(sessions / "rollout-elsewhere.jsonl", source / ".." / "elsewhere")
        fake_meta = {"type": "session_meta", "payload": {"cwd": str(source), "id": THREAD_ID}}
        (sessions / f"rollout-{THREAD_ID}.jsonl").write_text(
            json.dumps({"type": "response_item", "payload": {"text": str(source)}})
            + "\n"
            + json.dumps(fake_meta)
            + "\n"
        )
        (sessions / "rollout-invalid-id.jsonl").write_text(
            json.dumps({"type": "session_meta", "payload": {"cwd": str(source), "id": "not-a-uuid"}}) + "\n"
        )
        (sessions / "rollout-corrupt.jsonl.zst").write_bytes(b"not zstd")
        archived = codex / "archived_sessions" / "rollout-archived.jsonl"
        archived_bytes = self.write_rollout(archived, source)
        (sessions / "rollout-link.jsonl").symlink_to(archived)
        state = codex / "state_5.sqlite"
        with contextlib.closing(sqlite3.connect(state)) as db, db:
            db.execute("CREATE TABLE threads (id TEXT, cwd TEXT, rollout_path TEXT, archived INTEGER)")
            db.execute(
                "INSERT INTO threads VALUES (?, ?, ?, 0)", (THREAD_ID, str(source), str(sessions / "missing.jsonl"))
            )
            db.execute("INSERT INTO threads VALUES (?, ?, ?, 1)", (OTHER_THREAD_ID, str(source), str(archived)))
        db_bytes = state.read_bytes()
        config = codex / "config.toml"
        config_before = f'project = "{source}"\n'
        config.write_text(config_before)
        result = self.run_script("new-repo", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report["codex_resume"], {})
        self.assertEqual(
            report["mutations"][-1]["files"],
            [{"path": str((self.repo / "README.md").resolve()), "occurrences": 1}],
        )
        result = self.run_script("new-repo", "--apply", "--confirm", report["confirmation_token"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["codex_resume"], {})
        self.assertEqual(config.read_text(), config_before)
        self.assertEqual(archived.read_bytes(), archived_bytes)
        self.assertEqual(state.read_bytes(), db_bytes)

    def test_repo_scan_preserves_nested_codex_history(self) -> None:
        source = self.repo.resolve()
        codex = source / ".codex"
        self.env["CODEX_HOME"] = str(codex)
        active = codex / "sessions" / "rollout-active.jsonl"
        archived = codex / "archived_sessions" / "rollout-archived.jsonl.zst"
        history = {
            active: self.write_rollout(active, source),
            archived: self.write_rollout(archived, source, OTHER_THREAD_ID),
        }
        message = json.dumps({"text": str(source)}) + "\n"
        for name in ("history.jsonl", "session_index.jsonl", "state_5.sqlite-wal"):
            path = codex / name
            history[path] = message.encode()
            path.write_bytes(history[path])
        (codex / "config.toml").write_text(f'project = "{source}"\nname = "old-repo"\n')
        subprocess.run(["git", "add", "-f", ".codex"], cwd=source, check=True)
        subprocess.run(["git", "commit", "-qm", "nested codex fixture"], cwd=source, check=True)

        result = self.run_script("new-repo", "--dry-run", "--include-local-state")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        destination = source.with_name("new-repo")
        self.assertEqual(report["codex_resume"], {THREAD_ID: [str(destination)]})
        self.assertEqual(
            report["mutations"][-1]["files"],
            [
                {"path": str(codex / "config.toml"), "occurrences": 1},
                {"path": str(source / "README.md"), "occurrences": 1},
            ],
        )
        result = self.run_script(
            "new-repo", "--apply", "--include-local-state", "--confirm", report["confirmation_token"]
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        for original, before in history.items():
            self.assertEqual((destination / original.relative_to(source)).read_bytes(), before)
        self.assertEqual(
            (destination / ".codex/config.toml").read_text(), f'project = "{destination}"\nname = "old-repo"\n'
        )

    def collect(self, codex: Path, old_root: Path) -> list[tuple[str, int]]:
        env = self.env | {"PATH": os.environ["PATH"], "CODEX_HOME": str(codex)}
        with patch.dict(os.environ, env, clear=True):
            items = HELPER.collect_replacements(
                old_root, self.root / "new-repo", "old-repo", "new-repo", continuity_active=True
            )
        return [(str(item.path), item.occurrences) for item in items if not item.path.is_relative_to(old_root)]

    def test_prefilter_matches_full_scan(self) -> None:
        codex, old_root = self.continuity_fixture()
        if HELPER.shutil.which("rg") is None:
            self.skipTest("rg is not on PATH")
        filtered = self.collect(codex, old_root)
        with patch.object(HELPER, "prefilter", side_effect=lambda files, roots, pairs: files):
            full = self.collect(codex, old_root)
        self.assertEqual(filtered, full)
        names = {Path(path).name: count for path, count in filtered}
        self.assertEqual(names, {"hit.jsonl": 2, ".hidden.jsonl": 1, "config.toml": 1})

    def test_prefilter_falls_back_without_rg(self) -> None:
        codex, old_root = self.continuity_fixture()
        no_rg = self.root / "no-rg-bin"
        no_rg.mkdir()
        (no_rg / "git").symlink_to(HELPER.shutil.which("git") or "git")
        with patch.dict(os.environ, {"PATH": str(no_rg)}):
            self.assertIsNone(HELPER.shutil.which("rg"))
            files = [codex / "config.toml"]
            self.assertEqual(HELPER.prefilter(files, [codex], ((b"x", b"y"),)), files)
            fallback = self.collect(codex, old_root)
        names = {Path(path).name: count for path, count in fallback}
        self.assertEqual(names, {"hit.jsonl": 2, ".hidden.jsonl": 1, "config.toml": 1})

    def test_prefilter_falls_back_on_rg_error(self) -> None:
        codex, _ = self.continuity_fixture()
        bad = self.root / "bad-bin"
        bad.mkdir()
        rg = bad / "rg"
        rg.write_text("#!/bin/sh\nexit 2\n", encoding="utf-8")
        rg.chmod(rg.stat().st_mode | stat.S_IXUSR)
        files = [codex / "config.toml"]
        with patch.dict(os.environ, {"PATH": f"{bad}:{os.environ['PATH']}"}):
            self.assertEqual(HELPER.prefilter(files, [codex], ((b"x", b"y"),)), files)

    def test_claude_project_keys_use_utf16_and_signed_hash_of_full_path(self) -> None:
        cases = {
            "/a_é\U0001f680": "-a----",
            "/" + "a" * 199: "-" + "a" * 199,
            "/" + "a" * 200: "-" + "a" * 199 + "-b6ymvl",
            "/" + "a" * 198 + "\U0001f680": "-" + "a" * 198 + "--b5wp72",
            "/" + "X" * 199 + "-Y": "-" + "X" * 199 + "-kz7rv9",
        }
        for root, expected in cases.items():
            with self.subTest(root=root):
                self.assertEqual(HELPER.claude_project_name(Path(root)), expected)

    def test_pin_requires_explicit_config_home_and_safe_name(self) -> None:
        with patch.dict(os.environ, {"CLAUDE_CODE_PROJECT_DIR_NAME": "work"}, clear=True):
            self.assertIsNone(HELPER.pinned_claude_project())
            os.environ["CLAUDE_CONFIG_DIR"] = ""
            self.assertIsNone(HELPER.pinned_claude_project())
            os.environ["CLAUDE_CONFIG_DIR"] = str(self.root)
            for name in ("", "a" * 65, "../work", ".work", "é", "cOn", "prn", "aux", "nul", "COM0", "lPt9"):
                os.environ["CLAUDE_CODE_PROJECT_DIR_NAME"] = name
                self.assertIsNone(HELPER.pinned_claude_project(), name)
            for name in ("a" * 64, "COM10", "Work_1-2"):
                os.environ["CLAUDE_CODE_PROJECT_DIR_NAME"] = name
                self.assertEqual(HELPER.pinned_claude_project(), name)

    def test_pinned_store_requires_native_cwd_and_stays_in_place(self) -> None:
        old = self.repo.resolve()
        home = self.root / "custom-claude"
        self.env.update(CLAUDE_CONFIG_DIR=str(home), CLAUDE_CODE_PROJECT_DIR_NAME="work_1")
        project = home / "projects/work_1"
        project.mkdir(parents=True)
        unrelated = project / "other.jsonl"
        unrelated.write_text(json.dumps({"cwd": f"{old}-other", "message": {"cwd": str(old)}}))
        outside = self.root / "outside.jsonl"
        outside.write_text(json.dumps({"cwd": str(old)}))
        (project / "symlink.jsonl").symlink_to(outside)
        result = self.run_script("new-repo", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            json.loads(result.stdout)["mutations"][-1]["files"], [{"path": str(old / "README.md"), "occurrences": 1}]
        )

        transcript = project / "session.jsonl"
        transcript.write_text('{"type":"queue-operation"}\n' + json.dumps({"cwd": str(old / "src")}))
        unrelated.write_text(json.dumps({"cwd": f"{old}-other"}))
        result = self.run_script("new-repo", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        preview = json.loads(result.stdout)
        move = next(m for m in preview["mutations"] if m["kind"] == "claude-project-folder")
        self.assertFalse(move["enabled"])
        self.assertEqual(move["from"], str(project.resolve()))
        self.assertEqual(move["to"], move["from"])
        result = self.run_script("new-repo", "--apply", "--confirm", preview["confirmation_token"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            json.loads(transcript.read_text().splitlines()[-1])["cwd"], str(old.with_name("new-repo") / "src")
        )
        self.assertEqual(json.loads(unrelated.read_text())["cwd"], f"{old}-other")
        self.assertEqual(json.loads(outside.read_text())["cwd"], str(old))

    def test_claude_memory_nested_and_symlinked_files_do_not_activate_continuity(self) -> None:
        old = str(self.repo.resolve())
        project = Path(self.env["HOME"]) / ".claude/projects" / re.sub(r"[^A-Za-z0-9]", "-", old)
        memory = project / "memory"
        memory.mkdir(parents=True)
        (memory / "MEMORY.md").write_text(old)
        nested = memory / "nested.jsonl"
        nested.write_text(json.dumps({"cwd": old}))
        (project / "session.jsonl").symlink_to(nested)
        result = self.run_script("new-repo", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        mutations = json.loads(result.stdout)["mutations"]
        self.assertFalse(next(m for m in mutations if m["kind"] == "claude-project-folder")["enabled"])
        self.assertEqual(mutations[-1]["files"], [{"path": str(self.repo.resolve() / "README.md"), "occurrences": 1}])

    def test_foreign_only_derived_directory_neither_moves_nor_activates_continuity(self) -> None:
        old = self.repo.resolve()
        other = old.with_name("old_repo")
        project = Path(self.env["HOME"]) / ".claude/projects" / re.sub(r"[^A-Za-z0-9]", "-", str(other))
        project.mkdir(parents=True)
        foreign = project / "other.jsonl"
        original = json.dumps({"cwd": str(other), "message": str(old)})
        foreign.write_text(original)
        (project / "unknown.jsonl").write_text("{}")
        result = self.run_script("new-repo", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        preview = json.loads(result.stdout)
        self.assertFalse(preview["shared_claude_directory"])
        self.assertFalse(next(m for m in preview["mutations"] if m["kind"] == "claude-project-folder")["enabled"])
        result = self.run_script("new-repo", "--apply", "--confirm", preview["confirmation_token"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(foreign.read_text(), original)

    def test_shared_derived_directory_stays_in_place_and_updates_matching_paths(self) -> None:
        old = self.repo.resolve()
        new = old.with_name("new-repo")
        projects = Path(self.env["HOME"]) / ".claude/projects"
        shared = projects / re.sub(r"[^A-Za-z0-9]", "-", str(old))
        shared.mkdir(parents=True)
        (projects / re.sub(r"[^A-Za-z0-9]", "-", str(new))).mkdir()
        matching = shared / "matching.jsonl"
        matching.write_text(json.dumps({"cwd": str(old / "src")}))
        foreign = shared / "foreign.jsonl"
        original = json.dumps({"cwd": str(old.with_name("old_repo"))})
        foreign.write_text(original)
        result = self.run_script("new-repo", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        preview = json.loads(result.stdout)
        self.assertTrue(preview["shared_claude_directory"])
        self.assertFalse(next(m for m in preview["mutations"] if m["kind"] == "claude-project-folder")["enabled"])
        result = self.run_script("new-repo", "--apply", "--confirm", preview["confirmation_token"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(json.loads(result.stdout)["shared_claude_directory"])
        self.assertEqual(json.loads(matching.read_text())["cwd"], str(new / "src"))
        self.assertEqual(foreign.read_text(), original)

    def test_only_derived_directories_can_move_without_cwd_evidence(self) -> None:
        old = str(self.repo.resolve())
        home = self.root / "custom-claude"
        self.env["CLAUDE_CONFIG_DIR"] = str(home)
        project = home / "projects" / re.sub(r"[^A-Za-z0-9]", "-", old)
        project.mkdir(parents=True)
        (project / "session.jsonl").write_text(json.dumps({"message": old}))
        result = self.run_script("new-repo", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        mutations = json.loads(result.stdout)["mutations"]
        self.assertTrue(next(m for m in mutations if m["kind"] == "claude-project-folder")["enabled"])
        pin = home / "projects/work"
        project.rename(pin)
        self.env["CLAUDE_CODE_PROJECT_DIR_NAME"] = "work"
        result = self.run_script("new-repo", "--dry-run")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            json.loads(result.stdout)["mutations"][-1]["files"],
            [{"path": str(self.repo.resolve() / "README.md"), "occurrences": 1}],
        )

    def test_equal_derived_key_updates_in_place_and_distinct_existing_key_blocks(self) -> None:
        old = str(self.repo.resolve())
        project = Path(self.env["HOME"]) / ".claude/projects" / re.sub(r"[^A-Za-z0-9]", "-", old)
        project.mkdir(parents=True)
        transcript = project / "session.jsonl"
        transcript.write_text(json.dumps({"cwd": old}))
        project.with_name(project.name.removesuffix("old-repo") + "new-repo").mkdir()
        result = self.run_script("new-repo", "--dry-run")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("target Claude project directory exists", result.stderr)
        result = self.run_script("old_repo", "--apply", "--confirm", "owner/old-repo->owner/old_repo")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(transcript.read_text())["cwd"], str((self.root / "old_repo").resolve()))

    def test_custom_claude_project_is_moved(self) -> None:
        claude = self.root / "custom-claude"
        self.env["CLAUDE_CONFIG_DIR"] = str(claude)
        old_path = str(self.repo.resolve())
        project = claude / "projects" / re.sub(r"[^A-Za-z0-9]", "-", old_path)
        project.mkdir(parents=True)
        (project / "session.jsonl").write_text(json.dumps({"cwd": old_path}), encoding="utf-8")
        result = self.run_script("new-repo", "--apply", "--confirm", "owner/old-repo->owner/new-repo")
        self.assertEqual(result.returncode, 0, result.stderr)
        new_path = str((self.root / "new-repo").resolve())
        moved = claude / "projects" / re.sub(r"[^A-Za-z0-9]", "-", new_path)
        self.assertFalse(project.exists())
        self.assertEqual(json.loads((moved / "session.jsonl").read_text())["cwd"], new_path)

    def test_explicit_local_state_updates_preserve_executable_mode(self) -> None:
        files = ("PROMPT.md", "TODO.md", ".venv/bin/tool", ".cache/state")
        for name in files:
            target = self.repo / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text("old-repo\n", encoding="utf-8")
            target.chmod(0o755)
        subprocess.run(["git", "add", "-f", *files], cwd=self.repo, check=True)
        subprocess.run(["git", "commit", "-qm", "fixtures"], cwd=self.repo, check=True)
        result = self.run_script("new-repo", "--dry-run", "--include-local-state")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertTrue(report["include_local_state"])
        self.assertEqual(len(report["mutations"][-1]["files"]), 5)
        result = self.run_script(
            "new-repo", "--apply", "--include-local-state", "--confirm", "owner/old-repo->owner/new-repo"
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        for name in files:
            target = self.root / "new-repo" / name
            self.assertEqual(target.read_text(), "new-repo\n")
            self.assertEqual(stat.S_IMODE(target.stat().st_mode), 0o755)


if __name__ == "__main__":
    unittest.main()
