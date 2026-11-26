use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::{Command, Output, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "pikpaktui-playback-cli-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("config.toml"), "update_check = 'off'\n").unwrap();
        Self(dir)
    }

    fn sign_in(&self, owner: &str) {
        let session = json!({"user_id":owner,"access_token":format!("token-{owner}"),
                             "refresh_token":"test-refresh","expires_at_unix":4102444800_i64});
        fs::write(self.0.join("session.json"), session.to_string()).unwrap();
    }

    fn run(&self, args: &[&str], replies: &[Value]) -> (Output, Vec<Request>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_pikpaktui"));
        cmd.arg("events")
            .args(args)
            .env_clear()
            .current_dir(&self.0)
            .env("TMPDIR", &self.0)
            .env("TMP", &self.0)
            .env("TEMP", &self.0)
            .env("PIKPAKTUI_CONFIG_DIR", &self.0)
            .env("PIKPAK_AUTH_BASE_URL", &base)
            .env("PIKPAK_DRIVE_BASE_URL", &base)
            .env("NO_PROXY", "127.0.0.1")
            .env("ALL_PROXY", "http://127.0.0.1:9")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        for name in ["SystemRoot", "WINDIR"] {
            if let Some(value) = std::env::var_os(name) {
                cmd.env(name, value);
            }
        }
        let mut child = cmd.spawn().unwrap();
        let mut requests = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() >= deadline {
                child.kill().unwrap();
                panic!(
                    "{args:?} timed out: {:?}",
                    child.wait_with_output().unwrap()
                );
            }
            match listener.accept() {
                Ok((stream, _)) => {
                    let reply = replies.get(requests.len()).unwrap_or(&Value::Null);
                    requests.push(serve(stream, &base, reply));
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("{e}"),
            }
        }
        let output = child.wait_with_output().unwrap();
        assert_eq!(
            requests.len(),
            replies.len(),
            "{args:?}: {output:?} {requests:?}"
        );
        (output, requests)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug)]
struct Request {
    method: String,
    url: reqwest::Url,
    authorization: String,
    body: Value,
}

fn serve(mut stream: TcpStream, base: &str, reply: &Value) -> Request {
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut reader = BufReader::new(&stream);
    let mut first = String::new();
    reader.read_line(&mut first).unwrap();
    let mut fields = first.split_whitespace();
    let method = fields.next().unwrap().to_owned();
    let url = reqwest::Url::parse(base)
        .unwrap()
        .join(fields.next().unwrap())
        .unwrap();
    let mut authorization = String::new();
    let mut length = 0;
    let mut line = String::new();
    loop {
        line.clear();
        reader.read_line(&mut line).unwrap();
        if line.trim().is_empty() {
            break;
        }
        let (key, value) = line.split_once(':').unwrap();
        if key.eq_ignore_ascii_case("authorization") {
            authorization = value.trim().to_owned();
        } else if key.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let body = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap()
    };
    let payload = reply.to_string();
    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}", payload.len()).unwrap();
    Request {
        method,
        url,
        authorization,
        body,
    }
}

fn stdout(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn check_read(request: &Request, limit: &str, cursor: Option<&str>) {
    assert_eq!(request.method, "GET");
    assert_eq!(request.url.path(), "/drive/v1/events");
    assert_eq!(request.authorization, "Bearer token-alice");
    let q: std::collections::HashMap<_, _> = request.url.query_pairs().collect();
    assert_eq!(q["limit"], limit);
    assert_eq!(q.get("page_token").map(|s| s.as_ref()), cursor);
    assert_eq!(
        serde_json::from_str::<Value>(&q["filters"]).unwrap(),
        json!({"type":{"in":"TYPE_PLAY"}})
    );
}

#[test]
fn cloud_history_resume_and_reports_are_bound_to_the_original_player_account() {
    let fixture = Fixture::new();
    fixture.sign_in("alice");
    let (owner, _) = fixture.run(&["owner"], &[]);
    let owner = stdout(owner);
    let owner = owner.trim_end();
    assert_eq!(owner, "alice");
    let stamp = "2026-11-25T12:34:56Z";
    let page = json!({"events":[{
        "id":"event", "type":"TYPE_PLAY", "file_id":"F", "file_name":"former.mkv",
        "reference_resource":{"id":"F","name":"renamed.mkv"},
        "created_time":"2025-02-01T01:00:00Z", "updated_time":stamp,
        "params":{"play_seconds":"75","play_duration":"602"}
    }]});

    let (out, seen) = fixture.run(&["--play", "-J", "50"], std::slice::from_ref(&page));
    check_read(&seen[0], "50", None);
    let rows: Value = serde_json::from_str(&stdout(out)).unwrap();
    assert_eq!(rows[0]["type"], "TYPE_PLAY");
    assert_eq!(rows[0]["file_id"], "F");
    assert_eq!(rows[0]["params"], page["events"][0]["params"]);

    let (out, seen) = fixture.run(&["--play"], std::slice::from_ref(&page));
    check_read(&seen[0], "20", None);
    let text = stdout(out);
    for display in ["renamed.mkv", "[1:15/10:02]", "2026-11-25 12:34"] {
        assert!(text.contains(display), "{text}");
    }
    assert!(
        !text.contains("former.mkv") && !text.contains("2025-02-01"),
        "{text}"
    );

    let first = json!({"events":[{"file_id":"other"}],"next_page_token":"older+%3A"});
    let (out, seen) = fixture.run(&["progress", "F", "--owner", owner], &[first, page.clone()]);
    check_read(&seen[0], "100", None);
    check_read(&seen[1], "100", Some("older+%3A"));
    assert_eq!(
        serde_json::from_str::<Value>(&stdout(out)).unwrap(),
        json!({
            "event_id":"event","file_id":"F","name":"renamed.mkv",
            "position_ms":75000,"duration_ms":602000,"updated_at":stamp
        })
    );
    let (out, _) = fixture.run(&["progress", "absent", "--owner", owner], &[page]);
    assert_eq!(stdout(out).trim_end(), "null");

    let report = ["report", "F", "45123", "602999", "--owner", owner];
    let (out, seen) = fixture.run(&report, &[json!({})]);
    assert_eq!(stdout(out).trim_end(), "true");
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].url.path(), "/drive/v1/events");
    assert_eq!(seen[0].authorization, "Bearer token-alice");
    assert_eq!(
        seen[0].body,
        json!({"event":{"type":"TYPE_PLAY","file_id":"F",
        "params":{"play_seconds":"45","play_duration":"602"}}})
    );

    fixture.sign_in("bob");
    let (out, _) = fixture.run(&["owner"], &[]);
    assert_eq!(stdout(out).trim_end(), "bob");
    let (stale, _) = fixture.run(&report, &[]);
    assert!(
        !stale.status.success() && stale.stdout.is_empty(),
        "{stale:?}"
    );
    assert!(
        String::from_utf8_lossy(&stale.stderr).contains("account changed"),
        "{stale:?}"
    );
}
