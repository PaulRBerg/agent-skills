import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[2] / "skills" / "node-deps-bumper" / "scripts"


class BunPreflightTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        home = Path(temporary.name)
        self.root = home / "repo"
        self.member = self.root / "packages" / "web"
        self.member.mkdir(parents=True)
        self.env = {**os.environ, "XDG_CONFIG_HOME": str(home), "PATH": str(home)}
        (home / ".bunfig.toml").write_text("[install]\nminimumReleaseAge = 604800\n")
        (self.root / "bunfig.toml").write_text('[install]\nminimumReleaseAgeExcludes = ["tool"]\n')
        (self.root / "bun.lock").write_text("original")
        (self.root / ".npmrc").write_text("registry=https://registry.invalid")
        (self.root / "package.json").write_text(
            json.dumps(
                {
                    "name": "root",
                    "workspaces": {"packages": ["packages/*"], "catalog": {"lib": "^1.0.0"}},
                    "dependencies": {"other": "^1.0.0", "alias": "npm:real@^1.0.0"},
                }
            )
        )
        (self.member / "package.json").write_text(
            json.dumps(
                {
                    "name": "web",
                    "devDependencies": {"tool": "^1.0.0", "lib": "catalog:"},
                }
            )
        )
        self.table = home / "taze.txt"
        self.table.write_text(
            "tool ^1.0.0 → ^1.1.0\nother ^1.0.0 → ^1.1.0\nalias ^1.0.0 → ^1.1.0\nlib ^1.0.0 → ^1.1.0\n"
        )
        self.before = self.snapshot()
        self.bun = home / "bun"
        self.bun.write_text(
            f"#!{sys.executable}\n"
            + """
import json
import sys
from pathlib import Path
assert sys.argv[1:] == ["install", "--dry-run", "--ignore-scripts"]
assert Path("bun.lock").read_text() == "original"
assert Path(".npmrc").read_text() == "registry=https://registry.invalid"
assert "minimumReleaseAgeExcludes" in Path("bunfig.toml").read_text()
root = json.loads(Path("package.json").read_text())
member = json.loads(Path("packages/web/package.json").read_text())
assert member["devDependencies"]["lib"] == "catalog:"
assert root["dependencies"]["alias"] == "npm:real@^1.0.0"
if member["devDependencies"]["tool"] == "^1.1.0" or root["workspaces"]["catalog"]["lib"] == "^1.1.0":
    print("error: child (blocked by minimum-release-age: 604800 seconds)", file=sys.stderr)
    sys.exit(1)
"""
        )
        self.bun.chmod(0o755)

    def snapshot(self):
        return {file: file.read_bytes() for file in self.root.rglob("*") if file.is_file()}

    def run_script(self, name, *args):
        return subprocess.run(
            [sys.executable, SCRIPTS / name, *args],
            cwd=self.root,
            env=self.env,
            capture_output=True,
            text=True,
            check=False,
        )

    def test_isolates_blocked_workspace_and_catalog_updates(self):
        result = self.run_script("parse-taze-plan.py", "--input", self.table)
        self.assertEqual(result.returncode, 0, result.stderr)
        rows = {row["package"]: row for row in json.loads(result.stdout)["updates"]}
        self.assertEqual(rows["other"]["action"], "apply")
        self.assertEqual(rows["alias"]["action"], "review")
        for name in ("tool", "lib"):
            self.assertEqual(rows[name]["action"], "skip-age")
            self.assertIn("child", rows[name]["reason"])
        self.assertEqual(self.snapshot(), self.before)

    def test_rechecks_accepted_catalog_before_writing(self):
        plan = self.table.with_suffix(".json")
        plan.write_text(json.dumps({"updates": [{"package": "lib", "current": "^1.0.0", "available": "^1.1.0"}]}))
        for flags in ([], ["--write"]):
            result = self.run_script(
                "update-bun-catalogs.py", "--root", self.root, "--accepted-plan", plan, "--include", "lib", *flags
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("child", result.stderr)
            self.assertEqual(self.snapshot(), self.before)

    def test_reports_unrelated_failure_instead_of_holding_packages(self):
        self.bun.write_text(f"#!{sys.executable}\nraise SystemExit(2)\n")
        result = self.run_script("parse-taze-plan.py", "--input", self.table)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Bun preflight failed", result.stderr)
        self.assertEqual(result.stdout, "")

    def test_local_zero_disables_resolution(self):
        (self.root / "bunfig.toml").write_text("[install]\nminimumReleaseAge = 0\n")
        self.bun.unlink()
        result = self.run_script("parse-taze-plan.py", "--input", self.table)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(all(row["action"] == "apply" for row in json.loads(result.stdout)["updates"]))


if __name__ == "__main__":
    unittest.main()
