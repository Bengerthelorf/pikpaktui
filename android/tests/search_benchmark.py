"""Build the reproducible 100,000-entry fixture, then verify and time the JNI search."""
import argparse
from collections import defaultdict
from contextlib import contextmanager
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
import hashlib
import json
import math
import os
from pathlib import Path
import re
import sqlite3
from statistics import median
import subprocess
import time

from jni_smoke import JAVA_CLIENT

ROOT = Path(__file__).resolve().parents[2]
BASE = "http://127.0.0.1:9"
OWNER = "synthetic-search-benchmark-v1"
COUNT = 100_000
MIB = 1024 * 1024
START = datetime(2026, 11, 1, tzinfo=timezone.utc)
SNAPSHOT = "04d0" * 8
SCOPE = "base-03-deep-20"


@dataclass
class Row:
    id: str
    parent: str | None
    name: str
    category: str
    size: int = 0
    date: int | None = None
    total: int = 0
    children: int = 0


def stamp(day, offset=False):
    if day is None:
        return ""
    instant = START + timedelta(days=day)
    if offset:
        return instant.astimezone(timezone(timedelta(hours=8))).isoformat(timespec="seconds")
    return instant.isoformat(timespec="seconds").replace("+00:00", "Z")


def fixture_rows():
    rows = [Row("", None, "", "Folder")]
    leaves = []
    for trunk in range(16):
        head = f"base-{trunk:02d}"
        rows.append(Row(head, "", f"Collection {trunk:02d}", "Folder"))
        for depth in range(1, 25):
            branch = f"base-{trunk:02d}-deep-{depth:02d}"
            rows.append(Row(branch, head, f"Level {depth}", "Folder"))
            head = branch
        for leaf in range(64):
            folder = f"base-{trunk:02d}-leaf-{leaf:02d}"
            rows.append(Row(folder, head, f"Album {leaf:02d}", "Folder"))
            leaves.append(folder)
    rows.extend([Row("empty", "", "Empty folder", "Folder"), Row("hidden", None, "Detached", "Folder")])
    kinds = (("mp4", "Video"), ("jpg", "Image"), ("mkv", "Video"), ("txt", "Text"), ("flac", "Audio"),
             ("png", "Image"), ("bin", "Document"))
    for i in range(COUNT + 1 - len(rows)):
        parent = leaves[(i * 17 + i // 128) % len(leaves)]
        if i % 521 == 1:
            parent = "hidden"
        ext, category = kinds[i % len(kinds)]
        name = f"Sample {(i // 7) % 317:03d}.{ext}"
        size = (i % 101) * MIB
        day = None if i % 127 == 0 else (i // 9) % 30
        rows.append(Row(f"f{i:06d}", parent, name, category, size, day, size))
    rows[-1].size = rows[-1].total = 2**63 + 11
    by_id = {row.id: row for row in rows}
    for row in reversed(rows):
        if row.parent is not None:
            parent = by_id[row.parent]
            parent.total += row.total
            parent.children += 1
    assert len(rows) == COUNT + 1
    return rows


def truth(rows, *, root="", recursive=True, query="", kinds=None, byte_range=None, day_range=None, folders=False,
          sort="Name", descending=False):
    children = defaultdict(list)
    for row in rows:
        children[row.parent].append(row)

    def walk(parent):
        for row in children[parent]:
            yield row
            if recursive and row.category == "Folder":
                yield from walk(row.id)

    hits = []
    for row in walk(root):
        if folders and row.category != "Folder":
            continue
        if kinds and row.category not in kinds:
            continue
        if query.lower() not in row.name.lower():
            continue
        if byte_range and not byte_range[0] <= row.total <= byte_range[1]:
            continue
        if day_range and (row.date is None or not day_range[0] <= row.date <= day_range[1]):
            continue
        hits.append(row)
    if sort == "Size":
        assert all(row.category != "Folder" for row in hits)
        hits.sort(key=lambda row: (-row.size if descending else row.size, row.name.lower(), row.id))
    else:
        assert sort == "Name" and not descending
        hits.sort(key=lambda row: (row.category != "Folder", row.name.lower(), row.id))
    return [row.id for row in hits]


def scenarios(rows):
    media = ["Video", "Image"]
    broad = {"types": media, "min_bytes": str(8 * MIB), "max_bytes": str(72 * MIB),
             "time": {"field": "Modified", "from": stamp(4, True), "through": stamp(24)}}
    narrow = {"scope": {"parent": SCOPE, "recursive": True}, "types": media,
              "min_bytes": str(8 * MIB), "max_bytes": str(72 * MIB)}
    root_folders = {"directories_only": True, "scope": {"parent": "", "recursive": False}}
    return {
        "global_media": {
            "request": dict(op="drive_search_filtered", query="", sort="Size", descending=True, filters=broad),
            "ids": truth(rows, kinds=media, byte_range=(8 * MIB, 72 * MIB), day_range=(4, 24),
                         sort="Size", descending=True),
        },
        "global_media_keyword": {
            "request": dict(op="drive_search_filtered", query="SaMpLe 0", sort="Size", descending=True, filters=broad),
            "ids": truth(rows, query="SaMpLe 0", kinds=media, byte_range=(8 * MIB, 72 * MIB), day_range=(4, 24),
                         sort="Size", descending=True),
        },
        "deep_media": {
            "request": dict(op="drive_search_filtered", query="SaMpLe", filters=narrow, sort="Name"),
            "ids": truth(rows, root=SCOPE, query="SaMpLe", kinds=media, byte_range=(8 * MIB, 72 * MIB)),
        },
        "root_folders": {
            "request": dict(op="drive_search_filtered", query="", filters=root_folders, sort="Name"),
            "ids": truth(rows, recursive=False, folders=True),
        },
        "legacy_name": {
            "request": dict(op="drive_search_cached", query="sample 0", sort="Name"),
            "ids": truth(rows, query="sample 0"),
        },
    }


def generate(work):
    work.mkdir(parents=True, exist_ok=True)
    rows = fixture_rows()
    rust = (ROOT / "src/pikpak/index_store.rs").read_text()
    schema = re.search(r'const SCHEMA: &str = "([^"]+)";', rust)[1]
    revision = re.search(r'const SEARCH_REVISION_SCHEMA: &str = "([^"]+)";', rust)[1]
    fixture = work / "search.sqlite3"
    if fixture.exists():
        raise FileExistsError(fixture)
    now = int(time.time())
    with sqlite3.connect(fixture) as db:
        db.executescript(schema)
        db.executescript(revision)
        db.execute("INSERT INTO checkpoint VALUES(1,?,?,?)", (stamp(29), now, now))
        db.execute("UPDATE mobile_search_revision SET value=?", (SNAPSHOT,))
        db.executemany(
            "INSERT INTO items(id,parent,folder,name,size,modified,total,children,created) VALUES(?,?,?,?,?,?,?,?,?)",
            ((r.id, r.parent, r.category == "Folder", r.name, str(r.size), stamp(r.date, at % 2 == 1),
              str(r.total), r.children, stamp(r.date)) for at, r in enumerate(rows)),
        )
        assert db.execute("PRAGMA quick_check").fetchone() == ("ok",)
    workload = dict(base=BASE, owner=OWNER, snapshot=SNAPSHOT, count=COUNT, cases=scenarios(rows))
    (work / "workload.json").write_text(json.dumps(workload, indent=2) + "\n")
    session = dict(access_token="fixture", refresh_token="fixture", expires_at_unix=4102444800, user_id=OWNER)
    (work / "session.json").write_text(json.dumps(session) + "\n")
    digest = hashlib.sha256()
    for part in (BASE, BASE, OWNER):
        raw = part.encode()
        digest.update(len(raw).to_bytes(8, "big"))
        digest.update(raw)
    indexed = work / "folder-index" / f"{digest.hexdigest()}.sqlite3"
    indexed.parent.mkdir(exist_ok=True)
    indexed.hardlink_to(fixture)
    print(json.dumps({"entries": COUNT, "bytes": fixture.stat().st_size,
                      "case_counts": {name: len(case["ids"]) for name, case in workload["cases"].items()}}))


def java_command(work, library):
    source = work / "java" / "com" / "snaix" / "pikpak" / "NativeClient.java"
    source.parent.mkdir(parents=True, exist_ok=True)
    timing = r"""long started = System.nanoTime();
                String reply = client.request(line);
                System.out.println((System.nanoTime() - started) + "\t" + reply);"""
    source.write_text(JAVA_CLIENT.replace("System.out.println(client.request(line));", timing))
    subprocess.run(["javac", "-J-XX:-UsePerfData", f"-J-Djava.io.tmpdir={work}", "--release", "17",
                    "-d", str(work / "java"), str(source)], check=True, cwd=work)
    return ["java", "-XX:-UsePerfData", f"-Djava.io.tmpdir={work}", "--enable-native-access=ALL-UNNAMED",
            "-cp", str(work / "java"), "com.snaix.pikpak.NativeClient", str(library)]


@contextmanager
def client(command, work):
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, cwd=work,
                          env=dict(os.environ, PIKPAK_DRIVE_BASE_URL=BASE, PIKPAK_AUTH_BASE_URL=BASE)) as jvm:
        def call(request):
            jvm.stdin.write(json.dumps(request) + "\n")
            jvm.stdin.flush()
            elapsed, reply = jvm.stdout.readline().split("\t", 1)
            decoded = json.loads(reply)
            assert "error" not in decoded, (request, decoded)
            return decoded["value"], int(elapsed) / 1_000_000
        try:
            assert call(dict(op="init", path=str(work / "session.json")))[0] is True
            yield call
        finally:
            jvm.stdin.close()
            assert jvm.wait(timeout=10) == 0


def verify_pages(call, name, case):
    expected = case["ids"]
    actual = []
    request = dict(case["request"], limit=300)
    pages = 0
    while True:
        page, _ = call(request)
        assert page["count"] == len(expected), (name, page["count"], len(expected))
        batch = [row["id"] for row in page["files"]]
        assert batch == expected[len(actual):len(actual) + 300], (name, pages, batch[:4])
        actual.extend(batch)
        pages += 1
        if request["op"] == "drive_search_filtered":
            assert page["snapshot"] == SNAPSHOT and not page["snapshot_changed"], (name, page["snapshot"])
        assert page["has_next"] == (len(actual) < len(expected)), (name, len(actual), len(expected))
        if not page["has_next"]:
            break
        request["after"] = page["files"][-1]
        if "snapshot" in page:
            request["snapshot"] = page["snapshot"]
    assert actual == expected and len(set(actual)) == len(expected), name
    return {"matches": len(expected), "pages": pages, "unique": len(set(actual))}


def stats(times):
    return dict(n=len(times), median_ms=round(median(times), 3), p95_ms=round(sorted(times)[math.ceil(len(times)*.95)-1], 3),
                samples_ms=[round(t, 3) for t in times])


def benchmark(work, library, warm_samples, cold_samples):
    cases = json.loads((work / "workload.json").read_text())["cases"]
    command = java_command(work, library.resolve(strict=True))
    with client(command, work) as call:
        info = call(dict(op="core_info"))[0]
        for name, case in cases.items():
            print(json.dumps(dict(case=name, verification=verify_pages(call, name, case))), flush=True)
        for parent, expected in [("empty", 0), ("hidden", None), ("missing", None)]:
            page, _ = call(dict(op="drive_search_filtered", query="", filters={"scope": {"parent": parent}}))
            assert (page["count"] if page else None) == expected, parent
    print(json.dumps(dict(core=info, conditions="JNI method only; 300 rows; fresh JVM for cold; OS cache uncontrolled")))
    for name, case in cases.items():
        request = dict(case["request"], limit=300)
        cold, warm = [], []
        for _ in range(cold_samples):
            with client(command, work) as call:
                page, elapsed = call(request)
                assert page["count"] == len(case["ids"]), name
                cold.append(elapsed)
        with client(command, work) as call:
            for _ in range(5):
                call(request)
            for _ in range(warm_samples):
                page, elapsed = call(request)
                assert page["count"] == len(case["ids"]), name
                warm.append(elapsed)
        print(json.dumps(dict(case=name, cold=stats(cold), warm=stats(warm))), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--work", required=True, type=Path)
    parser.add_argument("--generate", action="store_true")
    parser.add_argument("--library", type=Path)
    parser.add_argument("--warm", type=int, default=30)
    parser.add_argument("--cold", type=int, default=5)
    args = parser.parse_args()
    work = args.work.resolve()
    if args.generate:
        generate(work)
    if args.library:
        benchmark(work, args.library, args.warm, args.cold)
