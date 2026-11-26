use std::collections::HashSet;

use anyhow::{Result, ensure};
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::{EventsResponse, PikPak, json_or_api_error, responses::EventEntry};

const PAGE_SIZE: u32 = 100;

// An event service error may arrive in a 2xx JSON object. Without checking it
// first, the optional fields in a history page would decode as an empty feed.
pub(super) fn event_reply(response: reqwest::blocking::Response, op: &str) -> Result<Value> {
    let payload: Map<String, Value> = json_or_api_error(response, op)?;
    ensure!(
        payload.get("error").is_none_or(|e| e.is_null() || e == "")
            && payload
                .get("error_code")
                .is_none_or(|e| e.is_null() || e == 0 || e == "0" || e == ""),
        "PikPak rejected {op}"
    );
    Ok(Value::Object(payload))
}

#[derive(Debug, Serialize)]
pub struct PlaybackEvent {
    pub event_id: Option<String>,
    pub file_id: String,
    pub name: String,
    pub position_ms: Option<i64>,
    pub duration_ms: Option<i64>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PlaybackHistoryPage {
    pub events: Vec<PlaybackEvent>,
    pub next_page_token: Option<String>,
}

fn nonblank(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

impl PlaybackEvent {
    fn from_event(event: EventEntry) -> Option<Self> {
        if event
            .event_type
            .as_deref()
            .is_some_and(|kind| kind != "TYPE_PLAY")
        {
            return None;
        }
        let millis = |key| i64::try_from(event.seconds(key)?).ok()?.checked_mul(1000);
        let position_ms = millis("play_seconds");
        let duration_ms = millis("play_duration");
        let name = event.playback_name().unwrap_or_default().to_owned();
        let updated_at = event.playback_updated_at().map(str::to_owned);
        let file_id = nonblank(event.file_id).or_else(|| nonblank(event.reference_resource?.id))?;
        Some(Self {
            event_id: nonblank(event.id),
            file_id,
            name,
            position_ms,
            duration_ms,
            updated_at,
        })
    }
}

impl From<EventsResponse> for PlaybackHistoryPage {
    fn from(page: EventsResponse) -> Self {
        Self {
            events: page
                .events
                .into_iter()
                .filter_map(PlaybackEvent::from_event)
                .collect(),
            next_page_token: page.next_page_token.filter(|t| !t.is_empty()),
        }
    }
}

impl PikPak {
    /// Owner captured when this client opened or signed in. Desktop player hooks
    /// receive this subject only after the stream has been resolved in its scope.
    #[cfg(not(pikpak_android_jni))]
    pub(crate) fn player_owner(&self) -> Option<&str> {
        (!self.user_id.trim().is_empty()).then_some(self.user_id.as_str())
    }

    #[cfg(not(pikpak_android_jni))]
    pub(crate) fn with_player_owner<T>(&self, work: impl FnOnce() -> Result<T>) -> Result<T> {
        match self.player_owner() {
            Some(owner) => self.with_playback_owner(owner, work),
            None => work(),
        }
    }

    #[cfg(not(pikpak_android_jni))]
    pub(crate) fn player_file_info(&self, id: &str) -> Result<super::FileInfoResponse> {
        self.with_player_owner(|| self.file_info(id))
    }

    /// Returns one page in server order. Pass back the opaque cursor unchanged.
    pub fn playback_history(
        &self,
        owner: &str,
        limit: u32,
        page_token: Option<&str>,
    ) -> Result<PlaybackHistoryPage> {
        ensure!(
            (1..=PAGE_SIZE).contains(&limit),
            "playback history limit must be 1..=100"
        );
        self.with_playback_owner(owner, || {
            let page = self.events_page(limit, true, page_token.filter(|t| !t.is_empty()))?;
            Ok(page.into())
        })
    }

    /// Finds a file's event across the owner's remote history, including older pages.
    pub fn playback_progress(&self, owner: &str, id: &str) -> Result<Option<PlaybackEvent>> {
        ensure!(!id.trim().is_empty(), "playback file ID is required");
        self.with_playback_owner(owner, || {
            let mut token = None;
            let mut seen = HashSet::new();
            loop {
                let page = PlaybackHistoryPage::from(self.events_page(
                    PAGE_SIZE,
                    true,
                    token.as_deref(),
                )?);
                if let Some(event) = page.events.into_iter().find(|event| event.file_id == id) {
                    return Ok(Some(event));
                }
                let Some(next) = page.next_page_token else {
                    return Ok(None);
                };
                ensure!(
                    seen.insert(next.clone()),
                    "repeated playback history page token"
                );
                token = Some(next);
            }
        })
    }

    /// Writes whole seconds under the account captured when the player opened. Callers
    /// coalesce pending snapshots per (owner, file) and space successful requests by at
    /// least 6.5 s. A successful HTTP response can still mean a cooldown-discarded update.
    pub fn report_playback(
        &self,
        owner: &str,
        id: &str,
        position_ms: i64,
        duration_ms: i64,
    ) -> Result<()> {
        ensure!(!id.trim().is_empty(), "playback file ID is required");
        ensure!(
            position_ms >= 1000 && duration_ms >= 1000,
            "playback position_ms and duration_ms must each be at least 1000"
        );
        self.with_playback_owner(owner, || {
            let body = json!({"event": {
                "type": "TYPE_PLAY",
                "file_id": id,
                "params": {
                    "play_seconds": (position_ms.min(duration_ms) / 1000).to_string(),
                    "play_duration": (duration_ms / 1000).to_string(),
                }
            }});
            let request = self
                .http
                .post(self.drive_url("drive/v1/events"))
                .bearer_auth(self.access_token()?)
                .json(&body);
            let response = self.send_authed("report playback", request)?;
            event_reply(response, "report playback")?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pikpak::{
        parity_tests::scripted_server,
        tests::{temp_test_dir, test_client},
    };
    use serde_json::Value;
    use std::{fs, path::PathBuf};

    const OWNER: &str = "playback-account";

    fn fixture(test: &str, base: String) -> (PikPak, PathBuf) {
        let dir = temp_test_dir(test);
        let client = test_client(base, dir.join("session.json"));
        client
            .update_session(|session| session.user_id = OWNER.into())
            .unwrap();
        (client, dir)
    }

    #[test]
    fn history_converts_cloud_events_and_keeps_the_opaque_cursor() {
        let body = json!({
            "events": [
                {"id":"EV1","file_id":"F1","file_name":"old.mp4","type":"TYPE_PLAY",
                 "updated_time":"2026-11-25T15:00:00+08:00","created_time":"2025-01-01T00:00:00Z",
                 "params":{"play_seconds":"115","play_duration":162},"progress":97,
                 "reference_resource":{"id":"other","name":"renamed.mp4"}},
                {"type":"TYPE_UPLOAD","file_id":"skip"},
                {"file_id":" ","reference_resource":{"id":" "}},
                {"id":" ","file_id":"","reference_resource":{"id":"F2"},"file_name":"fallback",
                 "params":{"play_seconds":"9223372036854776","play_duration":"-1"},
                 "updated_time":" ","created_time":"2025-02-01T00:00:00Z"},
                {"file_id":"F3","params":{"play_seconds":0,"play_duration":"unknown"}}
            ],
            "next_page_token":"new%3A00"
        });
        let (base, requests, server) = scripted_server(vec![(200, body.to_string())]);
        let (client, dir) = fixture("play-history", base);
        let page = client
            .playback_history(OWNER, 37, Some("old%3A00+H"))
            .unwrap();
        let parsed = serde_json::to_value(page).unwrap();
        assert_eq!(
            parsed,
            json!({
                "events": [
                    {"event_id":"EV1","file_id":"F1","name":"renamed.mp4","position_ms":115000,
                     "duration_ms":162000,"updated_at":"2026-11-25T15:00:00+08:00"},
                    {"event_id":null,"file_id":"F2","name":"fallback","position_ms":null,
                     "duration_ms":null,"updated_at":"2025-02-01T00:00:00Z"},
                    {"event_id":null,"file_id":"F3","name":"","position_ms":0,
                     "duration_ms":null,"updated_at":null}
                ],
                "next_page_token":"new%3A00"
            })
        );
        server.join().unwrap();
        let requests = requests.lock().unwrap();
        let path = requests[0]
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap();
        let url = reqwest::Url::parse(&format!("http://localhost{path}")).unwrap();
        assert_eq!(url.path(), "/drive/v1/events");
        let query: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(query["filters"], r#"{"type":{"in":"TYPE_PLAY"}}"#);
        assert_eq!(query["limit"], "37");
        assert_eq!(query["page_token"], "old%3A00+H");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn progress_reads_older_pages_and_distinguishes_absence_from_failure() {
        let first = r#"{"events":[{"file_id":"other"}],"next_page_token":"2"}"#;
        let middle = r#"{"events":[],"next_page_token":"3"}"#;
        let last = r#"{"events":[{"file_id":"mine","params":{"play_seconds":"42"}}],"next_page_token":""}"#;
        let (base, requests, server) = scripted_server(vec![
            (200, first),
            (200, middle),
            (200, last),
            (200, last),
            (200, first),
            (200, first),
            (500, "{}"),
            (200, r#"{"error_code":7}"#),
        ]);
        let (client, dir) = fixture("play-progress", base);
        let found = client.playback_progress(OWNER, "mine").unwrap().unwrap();
        assert_eq!(found.position_ms, Some(42_000));
        assert!(client.playback_progress(OWNER, "absent").unwrap().is_none());
        let error = client.playback_progress(OWNER, "absent").unwrap_err();
        assert!(
            error
                .to_string()
                .contains("repeated playback history page token")
        );
        assert!(
            client
                .playback_progress(OWNER, "absent")
                .unwrap_err()
                .to_string()
                .contains("500")
        );
        assert!(
            client
                .playback_progress(OWNER, "absent")
                .unwrap_err()
                .to_string()
                .contains("rejected")
        );
        server.join().unwrap();
        let requests = requests.lock().unwrap();
        assert!(
            requests
                .iter()
                .all(|r| r.starts_with("GET /drive/v1/events?") && r.contains("limit=100"))
        );
        assert!(!requests[0].contains("page_token="));
        assert!(requests[1].contains("page_token=2"));
        assert!(requests[2].contains("page_token=3"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn report_posts_whole_seconds_caps_position_and_allows_backward_seeks() {
        let (base, requests, server) = scripted_server(vec![
            (200, "{}"),
            (200, "{}"),
            (200, r#"{"error_code":7}"#),
            (500, "{}"),
        ]);
        let (client, dir) = fixture("play-report", base);
        client
            .report_playback(OWNER, "F1", 180_000, 162_999)
            .unwrap();
        client
            .report_playback(OWNER, "F1", 115_999, 162_999)
            .unwrap();
        assert!(
            client
                .report_playback(OWNER, "F1", 115_999, 162_999)
                .is_err()
        );
        assert!(
            client
                .report_playback(OWNER, "F1", 115_999, 162_999)
                .is_err()
        );
        server.join().unwrap();
        let requests = requests.lock().unwrap();
        for (request, position) in requests.iter().take(2).zip(["162", "115"]) {
            assert!(request.starts_with("POST /drive/v1/events HTTP/"));
            assert!(
                request
                    .to_lowercase()
                    .contains("authorization: bearer test-access")
            );
            let (_, body) = request.split_once("\r\n\r\n").unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(body).unwrap(),
                json!({
                    "event":{"type":"TYPE_PLAY","file_id":"F1",
                        "params":{"play_seconds":position,"play_duration":"162"}}
                })
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_invalid_history_limits_empty_ids_and_subsecond_reports() {
        let (client, dir) = fixture("play-invalid", String::new());
        for limit in [0, 101] {
            assert!(
                client
                    .playback_history(OWNER, limit, None)
                    .unwrap_err()
                    .to_string()
                    .contains("limit")
            );
        }
        assert!(
            client
                .playback_progress(OWNER, " ")
                .unwrap_err()
                .to_string()
                .contains("file ID")
        );
        assert!(
            client
                .report_playback(OWNER, "", 1000, 1000)
                .unwrap_err()
                .to_string()
                .contains("file ID")
        );
        for (position, duration) in [(-1, 2000), (999, 2000), (1000, 0), (1000, 999)] {
            assert!(
                client
                    .report_playback(OWNER, "file", position, duration)
                    .unwrap_err()
                    .to_string()
                    .contains("at least 1000")
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
