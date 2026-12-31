import json
import sqlite3
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SCRIPTS = Path(__file__).resolve().parents[2] / "skills/project-relocate/scripts"
with patch.object(sys, "path", [str(SCRIPTS), *sys.path]):
    from codex_desktop import DesktopError, plan_desktop

OLD = "/projects/foo"
NEW = "/foo"
OWNER = "electron-owner-atoms:hash"
EXPANDED = "sidebar-project-expanded-v1-codex:"
IMPORT = "external-agent-import-discovery:claude-code,other"
SAVED = "electron-owner-value:electron-saved-workspace-roots:hash"
ACTIVE = "active-workspace-roots"


class DesktopTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.home = Path(temp.name)
        self.legacy = self.home / ".codex-global-state.json"
        self.database = self.home / ".codex-global-state.sqlite"
        self.db = sqlite3.connect(self.database, isolation_level=None)
        self.addCleanup(self.db.close)
        self.db.execute("CREATE TABLE settings(scope TEXT,key TEXT,value TEXT,PRIMARY KEY(scope,key)) WITHOUT ROWID")

    def plan(self):
        return plan_desktop(self.home, Path(OLD), Path(NEW))

    def insert(self, key, value, scope="global"):
        self.db.execute("INSERT INTO settings VALUES(?,?,?)", (scope, key, json.dumps(value)))

    def read(self, key, scope="global"):
        return json.loads(
            self.db.execute("SELECT value FROM settings WHERE scope=? AND key=?", (scope, key)).fetchone()[0]
        )

    def test_scoped_updates_and_preview(self):
        self.insert("local-projects", {OLD: {"rootPaths": [OLD, OLD + "/nested", OLD + "-other"], "label": OLD}})
        self.insert(SAVED, [OLD])
        self.insert(ACTIVE, [OLD], "other")
        self.insert("sidebar-collapsed-groups", {OLD: True, OLD + "-other": False}, OWNER)
        self.insert(EXPANDED + OLD, False, OWNER)
        self.insert(EXPANDED + NEW, True, "other")
        self.insert(
            IMPORT,
            {"result": {"items": [{"details": None}, {"details": {"sessions": [{"cwd": OLD, "title": OLD}]}}]}},
            OWNER,
        )
        self.legacy.write_text(json.dumps({ACTIVE: [OLD], OWNER: {EXPANDED + OLD: True}, "note": OLD}))
        before = self.database.read_bytes()
        plan = self.plan()
        self.assertEqual(
            plan.summary(),
            [
                {"path": str(self.database), "occurrences": 6},
                {"path": str(self.legacy), "occurrences": 2},
            ],
        )
        self.assertEqual(self.database.read_bytes(), before)
        self.insert("unrelated", OLD)
        with plan.transaction():
            self.assertEqual(self.read(SAVED), [OLD])
        self.assertEqual(
            self.read("local-projects"), {OLD: {"rootPaths": [NEW, NEW + "/nested", OLD + "-other"], "label": OLD}}
        )
        self.assertEqual(self.read(SAVED), [NEW])
        self.assertEqual(self.read(ACTIVE, "other"), [OLD])
        self.assertEqual(self.read("sidebar-collapsed-groups", OWNER), {NEW: True, OLD + "-other": False})
        self.assertFalse(self.read(EXPANDED + NEW, OWNER))
        self.assertTrue(self.read(EXPANDED + NEW, "other"))
        items = self.read(IMPORT, OWNER)["result"]["items"]
        self.assertIsNone(items[0]["details"])
        sessions = items[1]["details"]["sessions"]
        self.assertEqual(sessions, [{"cwd": NEW, "title": OLD}])
        self.assertEqual(self.read("unrelated"), OLD)
        self.assertEqual(
            json.loads(self.legacy.read_bytes()), {ACTIVE: [NEW], OWNER: {EXPANDED + NEW: True}, "note": OLD}
        )
        self.assertEqual(self.plan().summary(), [])

    def test_only_rename_default_single_root_project(self):
        projects = {
            "default": {"name": "foo", "rootPaths": [OLD]},
            "custom": {"name": "bar", "rootPaths": [OLD]},
            "multiple": {"name": "foo", "rootPaths": [OLD, "/other"]},
            "nested": {"name": "foo", "rootPaths": [OLD + "/sub"]},
        }
        self.legacy.write_text(json.dumps({"local-projects": projects}))
        with plan_desktop(self.home, Path(OLD), Path("/skills")).transaction():
            pass
        result = json.loads(self.legacy.read_bytes())["local-projects"]
        self.assertEqual(result["default"], {"name": "skills", "rootPaths": ["/skills"]})
        self.assertEqual(result["custom"]["name"], "bar")
        self.assertEqual(result["multiple"]["name"], "foo")
        self.assertEqual(result["nested"]["name"], "foo")

    def test_concurrent_database_edit(self):
        self.insert(ACTIVE, [OLD])
        with self.assertRaisesRegex(DesktopError, "changed"), self.plan().transaction():
            self.db.execute("UPDATE settings SET value='[]'")
        self.assertEqual(self.read(ACTIVE), [])

    def test_concurrent_legacy_edit_rolls_back_sqlite(self):
        self.insert(ACTIVE, [OLD])
        self.legacy.write_text(json.dumps({ACTIVE: [OLD]}))
        with self.assertRaisesRegex(DesktopError, "changed"), self.plan().transaction():
            self.legacy.write_text("{}")
        self.assertEqual(self.legacy.read_text(), "{}")
        self.assertEqual(self.read(ACTIVE), [OLD])

    def test_failed_commit_restores_legacy(self):
        self.insert(ACTIVE, [OLD])
        original = json.dumps({ACTIVE: [OLD]})
        self.legacy.write_text(original)
        self.db.execute("BEGIN")
        self.read(ACTIVE)
        with self.assertRaisesRegex(DesktopError, "locked"), self.plan().transaction():
            pass
        self.db.rollback()
        self.assertEqual(self.legacy.read_text(), original)
        self.assertEqual(self.read(ACTIVE), [OLD])

    def test_rejects_key_collision(self):
        self.insert(EXPANDED + OLD, True, OWNER)
        self.insert(EXPANDED + NEW, False, OWNER)
        with self.assertRaisesRegex(DesktopError, "collision"):
            self.plan()

    def test_rejects_project_collision(self):
        self.insert("local-projects", {"a": {"rootPaths": [OLD]}, "b": {"rootPaths": [NEW]}})
        with self.assertRaisesRegex(DesktopError, "already contains"):
            self.plan()

    def test_symlinks_are_skipped(self):
        self.insert(ACTIVE, [OLD])
        self.db.close()
        self.database.symlink_to(self.database.rename(self.home / "db"))
        other = self.home / "settings"
        other.write_text(json.dumps({ACTIVE: [OLD]}))
        self.legacy.symlink_to(other)
        self.assertEqual(self.plan().summary(), [])


if __name__ == "__main__":
    unittest.main()
