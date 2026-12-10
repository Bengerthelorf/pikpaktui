"""Exercise the Droid transfer protocol against a local range-capable CDN."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
import select
import subprocess
import threading
import time


CHUNK = 8 * 1024 * 1024
PREFIX = 13
TRICKLE = 32 * 1024
SIZE = PREFIX + 5 * CHUNK + 71


def check_controlled_download(java, work):
    # The pattern crosses range boundaries, so swapped or duplicated chunks differ.
    pattern = bytes(range(251))
    content = (pattern * (SIZE // len(pattern) + 1))[:SIZE]
    part = work / "file.part"
    identity = work / "file.part.meta"
    dest = work / "file"
    session = work / "download-session.json"
    session.write_text(json.dumps(dict(access_token="token", refresh_token="r", expires_at_unix=4102444800)))
    release = threading.Event()
    simultaneous = threading.Barrier(4, timeout=10)
    requests = []
    mode = "stall"
    metadata_reads = 0

    class Endpoint(BaseHTTPRequestHandler):
        def do_GET(self):
            nonlocal metadata_reads
            if self.path.startswith("/drive/v1/files/file"):
                metadata_reads += 1
                reported_size = 0 if mode == "unknown-size" else SIZE
                link = f"{base}/cdn?revision={metadata_reads}"
                raw = json.dumps(dict(name="file", size=str(reported_size), web_content_link=link)).encode()
                self.send_response(200)
                self.send_header("Content-Length", str(len(raw)))
                self.end_headers()
                self.wfile.write(raw)
                return
            assert self.path.startswith("/cdn?revision="), self.path
            behavior = mode
            requested = self.headers.get("Range")
            requests.append(requested)
            start, end = 0, SIZE - 1
            status = 200
            if requested:
                left, right = requested.removeprefix("bytes=").split("-")
                start, end = int(left), int(right) if right else SIZE - 1
                status = 206
                if behavior == "expired" and self.path.endswith("=1") and start >= 4 * CHUNK:
                    self.send_response(403)
                    self.end_headers()
                    return
                if behavior == "rejected" or (behavior in ("resume-fallback", "restart-fallback")
                                               and right and start >= 4 * CHUNK):
                    self.send_response(416 if behavior == "rejected" else 200)
                    self.end_headers()
                    return
                if behavior == "restart-fallback" and not right:
                    start, end, status = 0, SIZE - 1, 200
            self.send_response(status)
            if status == 206:
                reported_start = start + (behavior == "bad-range")
                self.send_header("Content-Range", f"bytes {reported_start}-{end}/{SIZE}")
            self.send_header("Content-Length", str(end - start + 1))
            self.end_headers()
            if behavior == "bad-range":
                return
            if behavior == "stall":
                simultaneous.wait()
                if start != PREFIX:
                    self.wfile.write(content[start:start + TRICKLE])
                    release.wait(15)
                    return
            try:
                self.wfile.write(memoryview(content)[start:end + 1])
            except (ConnectionResetError, BrokenPipeError):
                pass  # The client can drop peer responses after a fallback or stop.

        def log_message(self, *_):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Endpoint) as server:
        base = f"http://127.0.0.1:{server.server_port}"
        threading.Thread(target=server.serve_forever, daemon=True).start()
        env = dict(os.environ, PIKPAK_DRIVE_BASE_URL=base, PIKPAK_AUTH_BASE_URL=base,
                   NO_PROXY="127.0.0.1", no_proxy="127.0.0.1")
        with subprocess.Popen(java, cwd=work, text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env) as jvm:
            def line(command):
                jvm.stdin.write(command + "\n")
                jvm.stdin.flush()
                assert select.select([jvm.stdout], [], [], 8)[0], f"timed out on {command}"
                return json.loads(jvm.stdout.readline())

            def call(op, **args):
                reply = line(json.dumps(dict(op=op, **args)))
                assert "value" in reply, (op, reply)
                return reply["value"]

            token = dict(transfer="task")
            download = dict(op="download", id="file", path=str(dest), **token)

            def begin(rate=None):
                call("transfer_begin", kind="download", **token)
                if rate is not None:
                    call("transfer_body_rate", bytes_per_second=rate, **token)
                assert line("async file " + json.dumps(download)) is None

            def end():
                call("transfer_end", **token)

            def seed():
                nonlocal metadata_reads
                metadata_reads = 0
                identity.write_text(json.dumps(dict(file_id="file", expected_size=SIZE)))
                part.write_bytes(content[:PREFIX])
                dest.write_bytes(b"previous destination")
                requests.clear()

            def finish(total=SIZE):
                assert line("join file") == {"value": SIZE}
                assert call("transfer_progress", **token) == {"bytes": SIZE, "total": total}
                assert dest.read_bytes() == content
                assert not part.exists() and not identity.exists()
                end()

            try:
                assert call("init", path=str(session))
                seed()
                begin()
                deadline = time.monotonic() + 8
                while time.monotonic() < deadline:
                    progress = call("transfer_progress", **token)
                    if (progress == {"bytes": PREFIX + CHUNK + 3 * TRICKLE, "total": SIZE}
                            and part.stat().st_size == PREFIX + CHUNK):
                        break
                    time.sleep(0.01)
                else:
                    raise AssertionError(f"wrong in-flight byte count: {progress}, {requests}")
                assert len(requests) == 4
                call("transfer_stop", **token)
                assert "error" in line("join file")  # peers still blocked on release
                assert call("transfer_progress", **token) == {"bytes": PREFIX + CHUNK, "total": SIZE}
                assert part.read_bytes() == content[:PREFIX + CHUNK]
                assert dest.read_bytes() == b"previous destination" and identity.exists()
                end()
                release.set()

                mode = "resume"
                requests.clear()
                begin()
                finish()
                expected = [f"bytes={s}-{min(s + CHUNK, SIZE) - 1}" for s in range(PREFIX + CHUNK, SIZE, CHUNK)]
                assert sorted(requests) == sorted(expected), requests

                for mode in ("resume-fallback", "restart-fallback"):
                    seed()
                    begin()
                    finish()
                    assert f"bytes={PREFIX + 4 * CHUNK}-" in requests, requests

                mode = "rejected"  # Even an open-ended Range returns 416.
                seed()
                begin()
                finish()
                assert requests[-2:] == [f"bytes={PREFIX}-", None], requests
                assert metadata_reads == 1

                mode = "expired"  # Refresh the URL once and resume the committed prefix.
                seed()
                begin()
                finish()
                assert metadata_reads == 2
                assert requests.count(f"bytes={PREFIX}-{PREFIX + CHUNK - 1}") == 1

                mode = "unknown-size"
                seed()
                part.unlink()
                identity.unlink()
                begin()
                finish(total=0)
                assert requests == [None]

                mode = "bad-range"
                seed()
                begin()
                assert "error" in line("join file")
                assert metadata_reads == 2
                assert part.read_bytes() == content[:PREFIX] and identity.exists()
                assert dest.read_bytes() == b"previous destination"
                assert call("transfer_progress", **token) == {"bytes": PREFIX, "total": SIZE}
                end()
                mode = "paced"
                seed()
                begin(512 * 1024)
                def rate_window(seconds):
                    start = time.monotonic()
                    first = call("transfer_progress", **token)["bytes"]
                    time.sleep(seconds)
                    last = call("transfer_progress", **token)["bytes"]
                    return round((last - first) / (time.monotonic() - start))

                time.sleep(0.25)
                first_rate = rate_window(1.8)
                assert 360_000 <= first_rate <= 550_000, first_rate
                assert len(requests) == 4, requests
                initial_requests = list(requests)
                call("transfer_body_rate", bytes_per_second=2 * 1024 * 1024, **token)
                time.sleep(0.2)
                second_rate = rate_window(1.8)
                assert 1_450_000 <= second_rate <= 2_200_000, second_rate
                assert requests == initial_requests, requests
                call("transfer_body_rate", bytes_per_second=0, **token)
                finish()
                assert metadata_reads == 1, metadata_reads
                print(json.dumps({"paced_bytes_per_second": [first_rate, second_rate],
                                  "range_requests_before_uncap": len(initial_requests), "metadata_reads": metadata_reads}))

                seed()
                begin(64 * 1024)
                time.sleep(0.3)
                stop_start = time.monotonic()
                call("transfer_stop", **token)
                assert "error" in line("join file")
                stop_delay = time.monotonic() - stop_start
                assert stop_delay < 0.5, stop_delay
                length = part.stat().st_size
                assert content[:length] == part.read_bytes() and identity.exists()
                end()
                begin()
                finish()
                print(json.dumps({"paced_cancel_ms": round(stop_delay * 1000, 1),
                                  "resume_prefix": length, "output_bytes": SIZE}))
            finally:
                release.set()
                jvm.stdin.close()
                server.shutdown()
    print("Controlled download JNI passed: four overlapping ranges, live bytes, stop, resume, fallback, link renewal, unknown size and malformed ranges.")
