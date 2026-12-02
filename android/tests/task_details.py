"""Check offline task details and one-page status reads through the Java JNI entry point."""
import json
import os
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from urllib.parse import parse_qsl, urlsplit

from jni_smoke import prepare_java_client


def verify(library, work):
    java = prepare_java_client(work, library)
    session = work / "session.json"
    session.write_text(json.dumps(dict(access_token="test", refresh_token="fixture",
                                       expires_at_unix=4102444800)))
    task_id = "T-1_2"
    detail = dict(op="task_detail", id=task_id)
    statuses = dict(op="task_statuses", id=task_id)
    task = dict(id=task_id, name="Movie", phase="PHASE_TYPE_RUNNING", progress=37,
                file_size="9007199254740993", file_id=None, message=None, created_time=None)
    cursor = "p+/=%2F"
    first = [dict(name="字幕", phase="PHASE_TYPE_COMPLETE", file_id="S"),
             dict(file_name="Movie.mp4", progress=12, reference_resource={"id": "M"})]
    last = [dict(file_name="trailer.mp4")]

    # Each valid network read expects exactly one HTTP request in this order.
    poll = (f"/drive/v1/tasks/{task_id}", {"type": "offline", "checkPhase": "true"})

    def page(token=""):
        return (f"/drive/v1/task/{task_id}/statuses",
                dict(limit="100", filters="{}", thumbnail_size="SIZE_LARGE",
                     page_token=token, **{"with": "reference_resource"}))

    responses = [
        (poll, 200, {**task, "params": {"predict_speed": "123"}}),
        (poll, 200, {"task": task}),
        (page(), 200, {"statuses": first, "next_page_token": cursor}),
        (page(cursor), 200, {"tasks": last, "next_page_token": ""}),
        (page(), 200, {"statuses": []}),
        (page(), 200, {"statuses": {}}),
        (poll, 404, {"error": "task_not_found"}),
    ]
    cases = [
        (detail, {"code": "auth"}),
        (statuses, {"code": "auth"}),
        (dict(op="init", path=str(session)), {"value": True}),
        (dict(detail, id="../bad"), {"code": "request"}),
        (dict(statuses, id=""), {"code": "request"}),
        (dict(statuses, page_token=5), {"code": "request"}),
        (detail, {"value": task}),
        (detail, {"value": task}),
        (statuses, {"value": dict(statuses=first, next_page_token=cursor)}),
        (dict(statuses, page_token=cursor), {"value": dict(statuses=last, next_page_token=None)}),
        (statuses, {"value": dict(statuses=[], next_page_token=None)}),
        (statuses, {"code": "request"}),
        (detail, {"code": "request"}),
    ]
    calls = []

    class Endpoint(BaseHTTPRequestHandler):
        def do_GET(self):
            url = urlsplit(self.path)
            index = len(calls)
            calls.append(((url.path, dict(parse_qsl(url.query, keep_blank_values=True))),
                          self.headers.get("Authorization")))
            _, status, body = responses[index] if index < len(responses) else (None, 400, {})
            raw = json.dumps(body).encode()
            self.send_response(status)
            self.send_header("Content-Length", str(len(raw)))
            self.end_headers()
            self.wfile.write(raw)

        def log_message(self, *_):
            pass

    with HTTPServer(("127.0.0.1", 0), Endpoint) as server:
        base = f"http://127.0.0.1:{server.server_port}"
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            run = subprocess.run(java, cwd=work, text=True, encoding="utf-8",
                                 input="".join(json.dumps(req) + "\n" for req, _ in cases),
                                 stdout=subprocess.PIPE, check=True, timeout=60,
                                 env=dict(os.environ, PIKPAK_DRIVE_BASE_URL=base, PIKPAK_AUTH_BASE_URL=base,
                                          NO_PROXY="127.0.0.1", no_proxy="127.0.0.1"))
        finally:
            server.shutdown()
            worker.join()

    for (req, expected), line in zip(cases, run.stdout.splitlines(), strict=True):
        reply = json.loads(line)
        if "code" in expected:
            assert isinstance(reply.pop("error", None), str), (req, reply)
        assert reply == expected, (req, reply, expected)
    assert calls == [(request, "Bearer test") for request, _, _ in responses], calls
    print(f"{len(cases)} task JNI requests passed ({len(calls)} HTTP reads)")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        verify(Path(sys.argv[1]).resolve(strict=True), Path(tmp))
