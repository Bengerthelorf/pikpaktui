"""JNI v1 folder scans with a scripted local PikPak endpoint (Python 3.11+, JDK 17+)."""
import json
import os
import queue
import select
import sqlite3
import subprocess
import sys
import tempfile
import threading
import unittest
from contextlib import closing
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

from jni_smoke import prepare_java_client

FILES = "/drive/v1/files"
LIBRARY = Path(sys.argv.pop(1)).resolve(strict=True)


def entry(id, parent="", size=None):
    row = dict(id=id, name=id, parent_id=parent, kind="drive#folder" if size is None else "drive#file")
    if size is not None:
        row["size"] = str(size)
    return row


ROOT = [entry("A"), entry("B"), entry("C"), entry("root-file", size=3)]
DRIVE = ROOT + [entry("a-file", "A", 10), entry("b-file", "B", 20)]


class Endpoint(BaseHTTPRequestHandler):
    def handle_call(self):
        url = urlsplit(self.path)
        query = parse_qs(url.query, keep_blank_values=True)
        parent = query.get("parent_id", [None])[0]
        actual = (self.command, url.path, parent)
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
        try:
            expected, status, body, gate, filters = self.server.script.get_nowait()
            if expected != actual:
                raise AssertionError(f"expected {expected}, got {actual}")
            if filters is not None:
                actual_filters = json.loads(query["filters"][0])
                if filters != actual_filters:
                    raise AssertionError(f"expected filters {filters}, got {actual_filters}")
            if gate:
                started, release = gate
                started.set()
                if not release.wait(10):
                    raise AssertionError("test did not release the pending request")
        except (AssertionError, queue.Empty) as exc:
            self.server.errors.append(f"unexpected HTTP request {actual}: {exc}")
            status, body = 500, {}
        raw = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    do_GET = do_POST = do_PATCH = handle_call

    def log_message(self, *_):
        pass


class FolderScans(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.work = Path(tmp.name)
        cls.java = prepare_java_client(cls.work, LIBRARY)
        cls.http = ThreadingHTTPServer(("127.0.0.1", 0), Endpoint)
        cls.addClassCleanup(cls.http.server_close)
        threading.Thread(target=cls.http.serve_forever, daemon=True).start()
        cls.addClassCleanup(cls.http.shutdown)
        base = f"http://127.0.0.1:{cls.http.server_port}"
        cls.jvm = subprocess.Popen(
            cls.java,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, cwd=cls.work,
            env=dict(os.environ, PIKPAK_AUTH_BASE_URL=base, PIKPAK_DRIVE_BASE_URL=base,
                     NO_PROXY="127.0.0.1", no_proxy="127.0.0.1"))
        cls.addClassCleanup(cls.stop_jvm)

    @classmethod
    def stop_jvm(cls):
        cls.jvm.stdin.close()
        try:
            cls.jvm.wait(timeout=10)
        finally:
            if cls.jvm.poll() is None:
                cls.jvm.kill()
                cls.jvm.wait()
            cls.jvm.stdout.close()

    def setUp(self):
        self.http.script = queue.Queue()
        self.http.errors = []
        self.account(self._testMethodName)

    def tearDown(self):
        self.assertEqual(self.http.errors, [])
        self.assertTrue(self.http.script.empty(), "missing expected HTTP request")

    def line(self, line):
        self.jvm.stdin.write(line + "\n")
        self.jvm.stdin.flush()
        self.assertTrue(select.select([self.jvm.stdout], [], [], 15)[0], f"no JNI reply for {line}")
        return json.loads(self.jvm.stdout.readline())

    def request(self, op, **args):
        return self.line(json.dumps(dict(op=op, **args)))

    def value(self, op, **args):
        reply = self.request(op, **args)
        self.assertNotIn("error", reply)
        return reply["value"]

    def account(self, name, user_id=""):
        path = self.work / (name + ".json")
        path.write_text(json.dumps(dict(access_token=name, refresh_token="refresh",
                                        expires_at_unix=4102444800, user_id=user_id)))
        self.assertTrue(self.value("init", path=str(path)))
        return path

    def expect(self, method, path, parent, body, status=200, gate=None, filters=None):
        self.http.script.put(((method, path, parent), status, body, gate, filters))

    def listing(self, parent, rows, gate=None):
        self.expect("GET", FILES, parent, {"files": rows}, gate=gate)

    def browse(self):
        self.listing("", ROOT)
        self.assertEqual([e["id"] for e in self.value("files")], [e["id"] for e in ROOT])

    def begin(self, key="scan", **hints):
        self.assertIsNone(self.value("folder_stats_begin", scan=key, **hints))

    def size(self, id, expected, key="scan"):
        reply = self.value("folder_stats", id=id, scan=key)
        self.assertEqual(reply, {"bytes": str(expected), "modified_at": None, "is_empty": expected == 0})

    def test_registered_nested_view_syncs_once_and_cache_survives_a_new_process(self):
        session = self.account("indexed-nested", "nested-owner")
        self.begin()
        started, release = threading.Event(), threading.Event()
        self.expect("GET", FILES, "*", {"files": DRIVE, "sync_time": "2026-11-24T01:00:00Z"},
                    gate=(started, release))
        self.line('async nestedA {"op":"folder_stats","scan":"scan","id":"A"}')
        self.assertTrue(started.wait(5))
        self.line('async nestedB {"op":"folder_stats","scan":"scan","id":"B"}')
        release.set()
        self.assertEqual(self.line("join nestedA")["value"]["bytes"], "10")
        self.assertEqual(self.line("join nestedB")["value"]["bytes"], "20")
        self.value("folder_stats_cancel", scan="scan")
        expected = {
            "A": {"bytes": "10", "modified_at": None, "is_empty": False},
            "C": {"bytes": "0", "modified_at": None, "is_empty": True},
            "missing": None,
        }
        request = dict(op="folder_stats_cached", ids=list(expected))
        self.assertEqual(self.value(**request), expected)
        # Use a fresh Java process to eliminate both Rust and Java memory caches.
        payload = "\n".join(map(json.dumps, (dict(op="init", path=str(session)), request))) + "\n"
        base = f"http://127.0.0.1:{self.http.server_port}"
        result = subprocess.run(
            self.java,
            cwd=self.work, input=payload, capture_output=True, text=True, check=True, timeout=15,
            env=dict(os.environ, PIKPAK_DRIVE_BASE_URL=base, PIKPAK_AUTH_BASE_URL=base,
                     NO_PROXY="127.0.0.1", no_proxy="127.0.0.1"))
        self.assertEqual(list(map(json.loads, result.stdout.splitlines())), [{"value": True}, {"value": expected}])
        # Logout and sign in under a different account at the identical app-private path.
        self.value("logout", path=str(session))
        self.account("indexed-nested", "other-owner")
        self.assertEqual(self.value(**request), dict.fromkeys(expected))

    def test_explicit_sync_refreshes_by_delta_and_full_reconciliation_is_opt_in(self):
        self.account("indexed-refresh", "refresh-owner")
        self.browse()
        self.begin(root=True)
        baseline = {"phase": {"eq": "PHASE_TYPE_COMPLETE"}, "trashed": {"eq": False}}
        self.expect("GET", FILES, "*", {"files": ROOT, "sync_time": "2025-03-04T09:00:00.010+08:00",
                                        "next_page_token": "p2"}, filters=baseline)
        self.expect("GET", FILES, "*", {"files": DRIVE[len(ROOT):],
                                        "sync_time": "2026-11-24T09:00:00.970+08:00"}, filters=baseline)
        self.assertIsNone(self.value("folder_index_sync", scan="scan"))
        self.size("A", 10)
        self.begin("refresh", root=True, fresh=True)
        self.assertEqual(self.request("folder_index_sync", scan="scan")["code"], "cancelled")
        self.expect("GET", FILES, "*", {"files": [dict(id="a-file", trashed=True)],
                    "sync_time": "2026-11-24T09:01:00.020+08:00"},
                    filters={"phase": {"eq": "PHASE_TYPE_COMPLETE"},
                             "modified_time": {"gt": "2026-11-24T08:59:59.970+08:00"}})
        self.size("A", 0, "refresh")
        self.size("B", 20, "refresh")
        self.expect("GET", FILES, "*", {"files": DRIVE, "sync_time": "2026-11-24T01:02:00Z"}, filters=baseline)
        self.assertIsNone(self.value("folder_index_sync", scan="refresh", force_full=True))
        self.size("A", 10, "refresh")

    def test_cached_listing_reads_only_visible_direct_children_for_current_account(self):
        def cached(parent):
            return self.value("drive_list_cached", parent=parent)

        self.assertIsNone(cached(""))  # The initial session has no stable account ID.
        session = self.account("list-shared", "list-owner")
        self.assertEqual(self.request("drive_list_cached")["code"], "request")
        self.assertEqual(self.request("drive_list_cached", parent=1)["code"], "request")
        self.assertIsNone(cached(""))
        photo = dict(entry("photo", "nested", 123), name="相片.jpg",
                     created_time="2026-11-20T01:00:00Z", modified_time="2026-11-21T01:00:00Z",
                     tags=[{"name": "STAR"}], thumbnail_link="https://example.invalid/photo.jpg")
        rows = [entry("A"), entry("nested", "A"), entry("empty", "A"), photo]
        self.begin()
        self.expect("GET", FILES, "*", {"files": rows, "sync_time": "2026-11-25T10:00:00Z"})
        self.value("folder_index_sync", scan="scan")

        # Compare the wire format with ordinary files. Any extra HTTP request fails tearDown.
        self.listing("nested", [photo])
        expected = [dict(row, parent_id="nested") for row in self.value("files", parent="nested")]
        self.assertEqual(cached("nested"), expected)
        self.assertEqual(cached(""), [dict(id="A", name="A", kind="Folder", parent_id="", size=0,
                                          created_time="", modified_time="", starred=False, thumbnail_link=None)])
        self.assertCountEqual([row["id"] for row in cached("A")], ["nested", "empty"])
        self.assertEqual(cached("empty"), [])
        self.assertIsNone(cached("photo"))
        self.assertIsNone(cached("missing"))

        self.value("logout", path=str(session))
        self.account("list-shared", "other-list-owner")
        self.assertIsNone(cached("nested"))
        self.value("logout", path=str(session))
        self.account("list-shared", "list-owner")
        self.assertEqual(cached("nested"), expected)

        self.begin("detach")
        self.expect("GET", FILES, "*", {"files": [dict(id="A", trashed=True)],
                    "sync_time": "2026-11-25T10:01:00Z"})
        self.value("folder_index_sync", scan="detach")
        self.assertEqual(cached(""), [])
        self.assertIsNone(cached("A"))
        self.assertIsNone(cached("nested"))
        self.value("drive_search_clear")
        self.assertIsNone(cached(""))

    def test_cached_listing_leaves_old_and_unreadable_indexes_untouched(self):
        self.account("list-old", "old-list-owner")
        directory = self.work / "folder-index"
        before = set(directory.glob("*.sqlite3"))
        self.begin()
        self.expect("GET", FILES, "*", {"files": DRIVE, "sync_time": "2026-11-25T10:00:00Z"})
        self.value("folder_index_sync", scan="scan")
        path, = set(directory.glob("*.sqlite3")) - before
        with closing(sqlite3.connect(path)) as db:
            db.executescript("""
                ALTER TABLE items DROP COLUMN created;
                ALTER TABLE items DROP COLUMN starred;
                ALTER TABLE items DROP COLUMN thumbnail;
                PRAGMA user_version=2;
            """)
        old = path.read_bytes()
        self.assertIsNone(self.value("drive_list_cached", parent="C"))
        self.assertEqual(path.read_bytes(), old)
        self.assertEqual(self.value("folder_stats_cached", ids=["A"])["A"]["bytes"], "10")
        path.write_bytes(b"invalid SQLite database")
        self.assertIsNone(self.value("drive_list_cached", parent=""))
        self.assertEqual(path.read_bytes(), b"invalid SQLite database")

    def test_media_index_pagination_scoped_delta_and_reset(self):
        def version():
            return self.value("drive_media_index_version")

        def snapshot(folder_id="", **fields):
            return self.value("drive_media_index_snapshot", folder_id=folder_id, **fields)

        def delta(folder_id, old, **fields):
            return self.value("drive_media_index_delta", folder_id=folder_id,
                              from_revision=old, **fields)

        def sync(rows, minute, full=False):
            key = f"media-{minute}"
            self.begin(key)
            self.expect("GET", FILES, "*", {"files": rows,
                        "sync_time": f"2026-11-25T10:{minute:02d}:00Z"})
            self.value("folder_index_sync", scan=key, force_full=full)

        self.assertIn("drive_media_index", self.value("core_info")["capabilities"])
        self.assertEqual(version()["state"], "unavailable")
        session = self.account("media-library", "media-owner")
        self.assertEqual(snapshot()["state"], "unavailable")
        film = dict(entry("film", "nested", 23), name="电影.mp4")
        leaf = entry("leaf", "A", 34)
        rows = [entry("A"), entry("B"), entry("empty"), entry("nested", "A"), film, leaf]
        sync(rows, 0)
        baseline = version()["revision"]
        self.assertEqual(snapshot("empty")["state"], "ready")
        self.assertEqual(snapshot("empty")["entries"], [])
        self.assertEqual(snapshot("missing")["state"], "missing")
        self.assertEqual(snapshot("film")["state"], "missing")

        result = snapshot(limit=1)
        ids = []
        while True:
            self.assertEqual(result["state"], "ready")
            self.assertEqual(result["revision"], baseline)
            ids.extend(row["id"] for row in result["entries"])
            if result["next_after"] is None:
                break
            result = snapshot(limit=1, revision=baseline, after=result["next_after"])
        self.assertCountEqual(ids, [row["id"] for row in rows])
        self.assertEqual({row["id"] for row in snapshot("A")["entries"]},
                         {"nested", "film", "leaf"})

        sync(rows, 1, full=True)
        self.assertEqual(version()["revision"], baseline)
        sync([film], 2)
        self.assertEqual(version()["revision"], baseline)
        self.assertEqual(delta("A", baseline)["entries"], [])

        page = snapshot("A", limit=1)
        sync([dict(film, parent_id="B"), dict(id="leaf", trashed=True)], 3)
        changed = version()["revision"]
        self.assertNotEqual(changed, baseline)
        self.assertEqual(snapshot("A", revision=baseline, after=page["next_after"])["state"],
                         "reset_required")
        self.assertEqual(delta("A", baseline)["entries"], [])
        self.assertCountEqual(delta("A", baseline)["removed_ids"], ["film", "leaf"])
        self.assertEqual([(row["id"], row["parent_id"]) for row in delta("B", baseline)["entries"]],
                         [("film", "B")])
        first = delta("", baseline, limit=1)
        self.assertEqual(first["entries"][0]["id"], "film")
        self.assertIsNotNone(first["next_after"])
        second = delta("", baseline, limit=1, revision=changed, after=first["next_after"])
        self.assertEqual(second["removed_ids"], ["leaf"])
        self.assertIsNone(second["next_after"])

        tree = dict(entry("nested", "A"), name="Branch")
        child = dict(film, id="child", parent_id="nested")
        sync([tree, child], 4)
        before_move = version()["revision"]
        sync([dict(tree, parent_id="B")], 5)
        self.assertEqual(delta("A", before_move)["state"], "reset_required")
        self.assertEqual(delta("B", before_move)["state"], "reset_required")
        self.assertEqual(delta("empty", before_move)["state"], "ready")
        self.assertEqual([(row["id"], row["parent_id"]) for row in delta("", before_move)["entries"]],
                         [("nested", "B")])
        self.assertEqual([row["id"] for row in snapshot("nested")["entries"]], ["child"])
        before_trash = version()["revision"]
        sync([dict(id="B", trashed=True)], 6)
        self.assertEqual(delta("", before_trash)["state"], "reset_required")
        self.assertEqual(snapshot("nested")["state"], "missing")
        self.assertCountEqual([row["id"] for row in snapshot()["entries"]], ["A", "empty"])
        last = version()["revision"]

        self.value("logout", path=str(session))
        self.account("media-library", "other-media-owner")
        self.assertEqual(version()["state"], "unavailable")
        # A revision from another committed account must also be rejected.
        sync([entry("other", size=5)], 7)
        self.assertEqual(delta("", last)["state"], "reset_required")
        self.value("logout", path=str(session))
        self.account("media-library", "media-owner")
        self.assertEqual(version()["revision"], last)
        self.value("drive_search_clear")
        self.assertEqual(version()["state"], "unavailable")
        sync([entry("empty")], 8)
        self.assertEqual(delta("", last)["state"], "reset_required")

    def test_media_revision_ignores_reconciled_detached_rows(self):
        self.account("media-detached", "media-detached-owner")
        self.begin()
        rows = [entry("A"), *[entry(f"video-{i}", "A", i) for i in range(10001)]]
        self.expect("GET", FILES, "*", {"files": rows, "sync_time": "2026-11-25T10:00:00Z"})
        self.value("folder_index_sync", scan="scan")
        self.begin("detach")
        self.expect("GET", FILES, "*", {"files": [dict(id="A", trashed=True)],
                    "sync_time": "2026-11-25T10:01:00Z"})
        self.value("folder_index_sync", scan="detach")
        revision = self.value("drive_media_index_version")["revision"]
        self.assertEqual(self.value("drive_media_index_snapshot")["entries"], [])
        self.begin("reconcile")
        self.expect("GET", FILES, "*", {"files": [], "sync_time": "2026-11-25T10:02:00Z"})
        self.value("folder_index_sync", scan="reconcile", force_full=True)
        self.assertEqual(self.value("drive_media_index_version")["revision"], revision)

    def test_media_delta_resets_a_restored_scope_and_its_descendants(self):
        self.account("media-restore", "media-restore-owner")
        root = [entry("A"), entry("B"), entry("nested", "A")]

        def sync(key, minute, rows, full=False, new_folder=None):
            self.begin(key)
            self.expect("GET", FILES, "*", {"files": rows,
                        "sync_time": f"2026-11-25T10:{minute:02}:00Z"})
            if new_folder is not None:
                self.listing(new_folder, [])
            self.value("folder_index_sync", scan=key, force_full=full)

        sync("baseline", 0, root + [entry("old", "nested", 15)])
        baseline = self.value("drive_media_index_version")["revision"]
        sync("detach", 1, [dict(id="A", trashed=True)])
        sync("restore", 2, root + [entry("new", "nested", 20)], full=True)
        restored = self.value("drive_media_index_version")["revision"]

        def delta(scope, revision):
            return self.value("drive_media_index_delta", folder_id=scope, from_revision=revision)

        self.assertEqual(delta("A", baseline)["state"], "reset_required")
        self.assertEqual(delta("nested", baseline)["state"], "reset_required")
        self.assertEqual(delta("B", baseline)["state"], "ready")
        snapshot = self.value("drive_media_index_snapshot", folder_id="nested")
        self.assertEqual([row["id"] for row in snapshot["entries"]], ["new"])
        sync("move-restored-descendant", 3, [entry("nested", "B")])
        self.assertEqual(delta("nested", baseline)["state"], "reset_required")
        self.assertEqual(delta("nested", restored)["state"], "ready")
        after_move = self.value("drive_media_index_version")["revision"]
        sync("increment", 4, [entry("next", "nested", 25), entry("new-folder", "B")],
             new_folder="new-folder")
        self.assertEqual([row["id"] for row in delta("nested", after_move)["entries"]], ["next"])
        self.assertCountEqual([row["id"] for row in delta("", after_move)["entries"]],
                              ["new-folder", "next"])

    def test_filename_search_shares_the_checkpoint_and_renames_by_delta(self):
        path = self.account("search-shared", "search-owner")
        args = dict(query="三上", sort="Name", descending=False, folder_stats=False, limit=300)
        self.assertIsNone(self.value("drive_search_cached", **args))
        self.begin()
        before = dict(entry("video", "A", 12), name="三上-old.mp4")
        self.expect("GET", FILES, "*", {"files": [entry("A"), before],
                    "sync_time": "2026-11-25T10:00:00Z"},
                    filters={"phase": {"eq": "PHASE_TYPE_COMPLETE"}, "trashed": {"eq": False}})
        self.value("folder_index_sync", scan="scan")
        old = self.value("drive_search_cached", **args)
        self.assertGreater(old["checked_at"], 0)
        self.assertEqual([f["name"] for f in old["files"]], ["三上-old.mp4"])
        self.assertEqual(old["count"], 1)
        self.assertFalse(old["has_next"])
        self.size("A", 12)

        def delta_filter(second):
            return {"phase": {"eq": "PHASE_TYPE_COMPLETE"}, "modified_time": {"gt": second}}

        self.begin("rename")
        self.expect("GET", FILES, "*", {"files": [dict(before, name="renamed.mp4")],
                    "sync_time": "2026-11-25T10:01:00Z"}, filters=delta_filter("2026-11-25T09:59:59Z"))
        self.value("folder_index_sync", scan="rename")
        empty = self.value("drive_search_cached", **args)
        self.assertEqual((empty["files"], empty["count"], empty["has_next"]), ([], 0, False))
        renamed = dict(args, query="RENAMED")
        found = self.value("drive_search_cached", **renamed)
        self.assertEqual([(f["id"], f["parent_id"], f["size"]) for f in found["files"]],
                         [("video", "A", "12")])

        self.begin("offline")
        self.expect("GET", FILES, "*", {"error": "service_unavailable"}, status=503,
                    filters=delta_filter("2026-11-25T10:00:59Z"))
        self.assertNotEqual(self.request("folder_index_sync", scan="offline", report_unavailable=True)["code"], "index_unavailable")
        self.assertEqual(self.value("drive_search_cached", **renamed), found)
        self.value("logout", path=str(path))
        self.account("search-shared", "other-search-owner")
        self.assertIsNone(self.value("drive_search_cached", **renamed))
        self.value("logout", path=str(path))
        self.account("search-shared", "search-owner")
        self.assertEqual(self.value("drive_search_cached", **renamed), found)
        self.value("drive_search_clear")
        self.assertIsNone(self.value("drive_search_cached", **renamed))
        self.assertEqual(self.value("folder_stats_cached", ids=["A"])["A"]["bytes"], "12")

    def test_search_sorts_all_matches_before_paging(self):
        self.account("search-many", "sort-owner")
        self.begin()
        # The newest page is last in the baseline. Several rows share each timestamp.
        rows = [dict(entry(f"match-{i:03}", size=i + 1),
                     modified_time=f"2026-11-25T10:{i // 60:02}:{i % 60 // 3 * 3:02}Z")
                for i in range(315)]
        self.expect("GET", FILES, "*", {"files": rows, "sync_time": "2026-11-26T00:00:00Z"})
        self.value("folder_index_sync", scan="scan")
        args = dict(query="match", sort="Recent", descending=True, folder_stats=False, limit=300)
        page = self.value("drive_search_cached", **args)
        self.assertEqual((page["count"], len(page["files"]), page["has_next"]), (315, 300, True))
        rest = self.value("drive_search_cached", **args, after=page["files"][-1])
        self.assertEqual((rest["count"], len(rest["files"]), rest["has_next"]), (315, 15, False))
        combined = page["files"] + rest["files"]
        self.assertEqual({f["id"] for f in combined}, {r["id"] for r in rows})
        self.assertEqual([f["modified_time"] for f in combined],
                         sorted([r["modified_time"] for r in rows], reverse=True))

    def test_index_unavailable_is_distinct_from_transient_errors(self):
        self.begin()
        self.assertEqual(self.request("folder_index_sync", scan="scan")["code"], "request")
        self.assertEqual(self.request("folder_index_sync", scan="scan", report_unavailable=True)["code"],
                         "index_unavailable")
        self.account("no-watermark", "watermark-owner")
        self.begin("baseline")
        self.listing("*", DRIVE)
        self.assertEqual(self.request("folder_index_sync", scan="baseline", report_unavailable=True)["code"], "index_unavailable")

    def test_only_named_404_filter_failure_rebuilds_the_checkpoint(self):
        self.account("cursor-recovery", "cursor-recovery-owner")
        self.begin()
        self.expect("GET", FILES, "*", {"files": DRIVE, "sync_time": "2026-11-24T09:00:00.970+08:00"})
        self.value("folder_index_sync", scan="scan")
        seen = {"phase": {"eq": "PHASE_TYPE_COMPLETE"}, "modified_time": {"gt": "2026-11-24T08:59:59.970+08:00"}}
        self.begin("error")
        self.expect("GET", FILES, "*", {"error": "file_not_found"}, status=404, filters=seen)
        self.assertIn("error", self.request("folder_index_sync", scan="error"))
        self.assertEqual(self.value("folder_stats_cached", ids=["A"])["A"]["bytes"], "10")
        self.begin("recover")
        self.expect("GET", FILES, "*", {"error": "file_invalid_file_filters"}, status=404, filters=seen)
        self.expect("GET", FILES, "*", {"files": DRIVE, "sync_time": "2026-11-24T10:00:00.970+08:00"},
                    filters={"trashed": {"eq": False}, "phase": {"eq": "PHASE_TYPE_COMPLETE"}})
        self.value("folder_index_sync", scan="recover")
        self.size("B", 20, "recover")

    def test_missing_sync_time_falls_back_to_requested_subtrees_once_per_view(self):
        self.account("indexed-unsupported", "unsupported-owner")
        self.browse()
        self.begin(root=True)
        self.listing("*", DRIVE)
        self.listing("A", [entry("a", "A", 19)])
        self.size("A", 19)
        self.listing("B", [])
        self.size("B", 0)
        self.assertEqual(self.value("folder_stats_cached", ids=["A", "B"]), {"A": None, "B": None})

    def test_cancel_during_explicit_sync_preserves_committed_snapshot(self):
        self.account("indexed-cancel", "cancel-owner")
        self.begin()
        self.expect("GET", FILES, "*", {"files": DRIVE, "sync_time": "2026-11-24T01:00:00Z"})
        self.value("folder_index_sync", scan="scan")
        self.begin("delta")
        started, release = threading.Event(), threading.Event()
        self.expect("GET", FILES, "*", {"files": [dict(id="a-file", trashed=True)],
                    "sync_time": "2026-11-24T01:01:00Z"}, gate=(started, release))
        self.line('async indexing {"op":"folder_index_sync","scan":"delta"}')
        self.assertTrue(started.wait(5))
        self.assertEqual(self.value("folder_stats_cached", ids=["A"])["A"]["bytes"], "10")
        self.assertEqual([row["id"] for row in self.value("drive_list_cached", parent="A")], ["a-file"])
        self.value("folder_stats_cancel", scan="delta")
        release.set()
        self.assertEqual(self.line("join indexing")["code"], "cancelled")
        self.assertEqual(self.value("folder_stats_cached", ids=["A"])["A"]["bytes"], "10")

    def test_checked_batch_once_and_cross_scan_hits(self):
        self.browse()
        self.begin(root=True)
        started, release = threading.Event(), threading.Event()
        self.listing("*", DRIVE, (started, release))
        self.line('async first {"op":"folder_stats","id":"A","scan":"scan"}')
        self.assertTrue(started.wait(5))
        self.line('async second {"op":"folder_stats","id":"B","scan":"scan"}')
        release.set()
        self.assertEqual(self.line("join first")["value"]["bytes"], "10")
        self.assertEqual(self.line("join second")["value"]["bytes"], "20")
        self.size("C", 0)
        self.value("folder_stats_cancel", scan="scan")
        self.begin("legacy")
        self.size("B", 20, "legacy")
        self.assertEqual(self.value("folder_stats", id="A")["bytes"], "10")
        self.browse()  # ordinary files still goes to the server
        self.begin("again", root=True)
        self.size("B", 20, "again")

    def test_cold_threshold_and_explicit_refresh(self):
        self.browse()
        self.begin()
        self.listing("A", [entry("a", "A", 7)])
        self.size("A", 7)
        self.begin("warm", root=True)  # two of three folders are cold: below the 75% threshold
        self.listing("B", [])
        self.size("B", 0, "warm")
        self.begin("fresh", root=True, fresh=True)
        self.assertEqual(self.request("folder_stats", scan="warm", id="B")["code"], "cancelled")
        self.listing("*", DRIVE)
        self.size("A", 10, "fresh")

    def test_incomplete_batch_falls_back_once_without_publishing(self):
        self.browse()
        self.begin(root=True)
        self.listing("*", [row for row in DRIVE if row["id"] != "root-file"])
        self.listing("A", [entry("x", "A", 29)])
        self.size("A", 29)
        self.listing("B", [])
        self.size("B", 0)

    def test_unsupported_batch_falls_back_for_root_itself(self):
        self.browse()
        self.begin(root=True)
        self.expect("GET", FILES, "*", {}, status=400)
        self.listing("", ROOT)
        for id in ("A", "B", "C"):
            self.listing(id, [])
        self.size("", 3)

    def test_missing_root_witness_and_account_and_mutation_boundaries(self):
        self.begin(root=True)
        self.listing("A", [entry("a", "A", 4)])
        self.size("A", 4)
        self.browse()
        self.begin("before", root=True)
        self.expect("PATCH", FILES + "/A", None, {})
        self.value("rename", id="A", name="renamed")
        self.assertEqual(self.request("folder_stats", scan="before", id="A")["code"], "cancelled")
        self.begin("after", root=True)  # a pre-mutation root cannot authorize a wildcard
        self.listing("A", [])
        self.size("A", 0, "after")
        self.account("other-account")
        self.assertEqual(self.request("folder_stats", scan="after", id="A")["code"], "cancelled")
        self.begin("new", root=True)
        self.listing("A", [entry("b", "A", 22)])
        self.size("A", 22, "new")

    def test_cancel_running_batch_does_not_fallback_or_publish(self):
        self.browse()
        self.begin(root=True)
        started, release = threading.Event(), threading.Event()
        self.listing("*", DRIVE, (started, release))
        self.line('async inFlight {"op":"folder_stats","id":"A","scan":"scan"}')
        self.assertTrue(started.wait(5))
        self.value("folder_stats_cancel", scan="scan")
        self.begin()  # immediate key reuse while the old HTTP request is still in flight
        release.set()
        self.assertEqual(self.line("join inFlight")["code"], "cancelled")
        self.listing("A", [entry("a", "A", 9)])
        self.size("A", 9)

    def test_late_root_listing_cannot_replace_the_newer_visible_root(self):
        started, release = threading.Event(), threading.Event()
        self.listing("", [entry("old")], (started, release))
        self.line('async older {"op":"files"}')
        self.assertTrue(started.wait(5))
        self.browse()
        release.set()
        self.assertEqual(self.line("join older")["value"][0]["id"], "old")
        self.begin(root=True)
        self.listing("unlisted", [])  # unrelated folder queries cannot consume the root batch
        self.size("unlisted", 0)
        self.listing("*", DRIVE)
        self.size("B", 20)

    def test_begin_and_cancel_during_login_do_not_wait_for_network(self):
        started, release = threading.Event(), threading.Event()
        self.expect("POST", "/v1/auth/signin", None,
                    {"access_token":"login", "refresh_token":"ok", "expires_in":3600},
                    gate=(started, release))
        self.line("async login " + json.dumps(dict(op="login", path=str(self.work / "login.json"),
                                                   email="fixture@example.invalid", password="fixture",
                                                   challenge_token="solved")))
        self.assertTrue(started.wait(5))
        self.begin("old", root=True, fresh=True)
        self.begin("cancel")
        self.value("folder_stats_cancel", scan="cancel")
        release.set()
        self.assertIsNone(self.line("join login")["value"])
        self.assertEqual(self.request("folder_stats", scan="old", id="A")["code"], "cancelled")

    def test_files_still_refreshes_rejected_credentials(self):
        self.browse()
        self.expect("GET", FILES, "", {"error":"UNAUTHENTICATED"}, status=401)
        self.expect("POST", "/v1/auth/token", None, {"access_token":"renewed", "expires_in":3600})
        self.browse()
        self.expect("GET", FILES, "", {}, status=500)
        self.assertIn("error", self.request("files"))
        self.begin(root=True)
        self.listing("A", [])
        self.size("A", 0)


if __name__ == "__main__":
    unittest.main(verbosity=2)
