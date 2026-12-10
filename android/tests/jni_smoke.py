"""Exercise the Java ABI and JSON envelopes using a host cdylib and a JDK."""
import hashlib
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import tomllib
from urllib.parse import parse_qs, urlsplit

from controlled_download import check_controlled_download

ROOT = Path(__file__).resolve().parents[2]
JAVA_CLIENT = """
package com.snaix.pikpak;
import java.io.*;
import java.nio.charset.StandardCharsets;

public class NativeClient {
    private native String request(String json);
    public static void main(String[] args) throws Exception {
        System.load(args[0]);
        var client = new NativeClient();
        var input = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        var jobs = new java.util.HashMap<String, java.util.concurrent.CompletableFuture<String>>();
        for (String line; (line = input.readLine()) != null; ) {
            if (line.startsWith("async ")) {
                String[] parts = line.split(" ", 3);
                jobs.put(parts[1], java.util.concurrent.CompletableFuture.supplyAsync(
                    () -> client.request(parts[2])));
                System.out.println("null");
            } else if (line.startsWith("join ")) {
                System.out.println(jobs.remove(line.substring(5)).get(10, java.util.concurrent.TimeUnit.SECONDS));
            } else {
                System.out.println(client.request(line));
            }
        }
    }
}
"""


def prepare_java_client(work, library):
    source = work / "com" / "snaix" / "pikpak" / "NativeClient.java"
    source.parent.mkdir(parents=True, exist_ok=True)
    source.write_text(JAVA_CLIENT)
    subprocess.run(["javac", "-J-XX:-UsePerfData", f"-J-Djava.io.tmpdir={work}",
                    "--release", "17", "-d", str(work), str(source)], check=True, cwd=work)
    return ["java", "-XX:-UsePerfData", f"-Djava.io.tmpdir={work}", "--enable-native-access=ALL-UNNAMED",
            "-cp", str(work), "com.snaix.pikpak.NativeClient", str(library)]


def smoke(library, work):
    java = prepare_java_client(work, library)
    session = work / "旧会话.json"
    session.write_text(json.dumps(dict(access_token="test", refresh_token="old", expires_at_unix=0)))
    upload = work / "📁.bin"
    upload.write_bytes(b"fixture")
    gcid = hashlib.sha1(hashlib.sha1(upload.read_bytes()).digest()).hexdigest().upper()
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    metadata = dict(api=1, upstream=head, version=version, capabilities=["folder_index", "drive_search_cached", "drive_search_filtered", "drive_list_cached", "drive_media_index", "drive_space", "drive_duplicates", "playback_history", "task_details", "controlled_download_ranges", "controlled_download_body_rate", "controlled_upload_progress", "resource_preview", "archive_preview"],
                    source="github-actions" if "GITHUB_SHA" in os.environ else "local-worktree")

    # Each pair specifies a request and the v1 response fields it must preserve.
    cases = [
        ("{", {"code": "request"}),
        (dict(op="core_info"), {"value": metadata}),
        (dict(op="files"), {"code": "auth"}),
        (dict(op="drive_list_cached", parent=""), {"code": "auth"}),
        (dict(op="drive_space", parent="", view="tree", limit=25), {"code": "auth"}),
        (dict(op="playback_owner"), {"code": "auth"}),
        (dict(op="drive_search_cached", query="x"), {"code": "auth"}),
        (dict(op="drive_search_filtered", query="", filters={"directories_only": True}), {"code": "auth"}),
        (dict(op="drive_duplicate_page", snapshot="no-account", limit=1), {"code": "auth"}),
        (dict(op="init", path=str(work / "missing.json")), {"value": False}),
        (dict(op="init", path=str(session)), {"value": True}),
        (dict(op="playback_owner"), {"code": "owner_unavailable"}),
        (dict(op="hash", path=str(upload)), {"value": gcid}),
        (dict(op="folder_stats_begin", scan="root"), {"value": None}),
        (dict(op="folder_stats_cancel", scan="root"), {"value": None}),
        (dict(op="folder_stats", scan="root", id=""), {"code": "cancelled"}),
    ]
    for kind in ("upload", "download"):
        transfer = dict(transfer=kind)
        progress = dict(bytes=0, total=0)
        if kind == "upload":
            progress["stage"] = ""
        cases.extend([
            (dict(op="transfer_begin", kind=kind, **transfer), {"value": None}),
            (dict(op="transfer_progress", **transfer), {"value": progress}),
            (dict(op="transfer_status", **transfer), {"value": progress}),
            (dict(op="transfer_stop", **transfer), {"value": None}),
            (dict(op=kind, id="file", path=str(upload), **transfer), {"code": "request"}),
            (dict(op="transfer_end", **transfer), {"value": None}),
            (dict(op="transfer_progress", **transfer), {"code": "request"}),
        ])
    cases.extend([
        (dict(op="logout", path=str(session)), {"value": None}),
        (dict(op="init", path=str(session)), {"value": False}),
    ])

    alice, bob = [work / f"{owner}.json" for owner in ("alice", "bob")]
    for path in (alice, bob):
        path.write_text(json.dumps(dict(user_id=path.stem, access_token=f"token-{path.stem}",
                                        refresh_token="fixture", expires_at_unix=4102444800)))
    updated = "2026-09-24T09:00:00Z"
    cursor = "older+%3A"

    def row(file):
        return dict(event_id=f"event-{file}", file_id=file, name=f"{file}.mp4",
                    position_ms=12000, duration_ms=65000, updated_at=updated)

    report = dict(op="report_playback", owner="alice", id="movie", position_ms=27999, duration_ms=65500)
    cases.extend([
        (dict(op="init", path=str(alice)), {"value": True}),
        (dict(op="playback_owner"), {"value": "alice"}),
        (dict(op="playback_history", owner="alice", limit=4),
         {"value": dict(events=[row("recent")], next_page_token=cursor)}),
        (dict(op="playback_progress", owner="alice", id="movie"), {"value": row("movie")}),
        (report, {"value": True}),
        (dict(op="init", path=str(bob)), {"value": True}),
        (dict(op="playback_owner"), {"value": "bob"}),
        (report, {"code": "owner_changed"}),
        (dict(op="links", owner="alice", id="movie"), {"code": "owner_changed"}),
    ])

    calls = []

    class Endpoint(BaseHTTPRequestHandler):
        def handle_call(self):
            url = urlsplit(self.path)
            params = parse_qs(url.query)
            request_body = self.rfile.read(int(self.headers.get("Content-Length", "0")))
            calls.append((self.command, url.path, self.headers.get("Authorization"), params, request_body))
            older = params.get("page_token") == [cursor]
            file = "movie" if older else "recent"
            event = dict(id=f"event-{file}", type="TYPE_PLAY", file_id=file, file_name=f"{file}.mp4",
                         updated_time=updated, params=dict(play_seconds="12", play_duration="65"))
            body = dict(events=[event], next_page_token="" if older else cursor) if self.command == "GET" else {}
            raw = json.dumps(body).encode()
            self.send_response(200 if url.path == "/drive/v1/events" else 404)
            self.send_header("Content-Length", str(len(raw)))
            self.end_headers()
            self.wfile.write(raw)

        do_GET = do_POST = handle_call

        def log_message(self, *_):
            pass

    with HTTPServer(("127.0.0.1", 0), Endpoint) as server:
        base = f"http://127.0.0.1:{server.server_port}"
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            lines = [req if isinstance(req, str) else json.dumps(req, ensure_ascii=False) for req, _ in cases]
            run = subprocess.run(java, cwd=work, input="\n".join(lines) + "\n",
                                 text=True, encoding="utf-8", stdout=subprocess.PIPE, check=True, timeout=60,
                                 env=dict(os.environ, PIKPAK_AUTH_BASE_URL=base, PIKPAK_DRIVE_BASE_URL=base,
                                          NO_PROXY="127.0.0.1", no_proxy="127.0.0.1"))
        finally:
            server.shutdown()
            worker.join()
    for (req, expected), line in zip(cases, run.stdout.splitlines(), strict=True):
        reply = json.loads(line)
        if "code" in expected:
            assert isinstance(reply.get("error"), str) and "value" not in reply, (req, reply)
        else:
            assert "error" not in reply, (req, reply)
        for key, value in expected.items():
            assert reply[key] == value, (req, reply, expected)
    assert not session.exists()
    assert [(method, path, auth) for method, path, auth, _, _ in calls] == [
        (method, "/drive/v1/events", "Bearer token-alice") for method in ("GET", "GET", "GET", "POST")
    ], calls
    for (_, _, _, params, _), limit, token in zip(calls[:3], ("4", "100", "100"), ([], [], [cursor]), strict=True):
        assert json.loads(params["filters"][0]) == {"type": {"in": "TYPE_PLAY"}}, params
        assert params["limit"] == [limit] and params.get("page_token", []) == token, params
    assert json.loads(calls[-1][4]) == {"event": {"type": "TYPE_PLAY", "file_id": "movie",
                                                 "params": {"play_seconds": "27", "play_duration": "65"}}}
    print(f"{len(cases)} JNI requests passed. core_info = {json.dumps(metadata)}")
    check_controlled_download(java, work)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        smoke(Path(sys.argv[1]).resolve(strict=True), Path(tmp))
