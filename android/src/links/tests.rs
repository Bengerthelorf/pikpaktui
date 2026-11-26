use super::{FileInfoResponse, play};
use serde_json::{Value, json};

fn rows(file: Value) -> Vec<Value> {
    let info: FileInfoResponse = serde_json::from_value(file).unwrap();
    play(&info)
}

#[test]
fn same_label_renditions_keep_their_ids_when_urls_and_order_change() {
    let rendition =
        |id: &str, url: &str| json!({"media_id": id, "media_name": "HD", "link": {"url": url}});
    let first = rows(json!({"name": "movie", "medias": [
        rendition("a", "https://example.invalid/old-a"),
        rendition("b", "https://example.invalid/old-b"),
    ]}));
    let refreshed = rows(json!({"name": "movie", "medias": [
        rendition("b", "https://example.invalid/new-b"),
        rendition("a", "https://example.invalid/new-a"),
    ]}));
    assert_eq!(first.len(), 2);
    assert_eq!(refreshed.len(), 2);
    for (before, after, id) in [
        (&first[0], &refreshed[1], "a"),
        (&first[1], &refreshed[0], "b"),
    ] {
        assert_eq!(before["label"], "HD");
        assert_eq!(after["label"], "HD");
        assert_eq!(before["media_id"], id);
        assert_eq!(after["media_id"], id);
        assert_eq!(before["url"], format!("https://example.invalid/old-{id}"));
        assert_eq!(after["url"], format!("https://example.invalid/new-{id}"));
    }
}

#[test]
fn only_supplied_flags_ids_and_valid_pixel_dimensions_are_exported() {
    let play = rows(json!({"name": "movie", "medias": [
        {"media_name": "4K", "media_id": "", "is_origin": false, "video": {"width": 3840}},
        {"media_name": "1080p", "media_id": "  ", "video": {"width": -1, "height": 2147483648_i64}},
        {"media_id": "source", "is_origin": true, "video": {"width": 0, "height": 804}},
    ]}));
    assert_eq!(play.len(), 3);
    assert_eq!(play[0]["label"], "Original · 804p");
    assert_eq!(play[0]["is_original"], true);
    assert_eq!(play[0]["media_id"], "source");
    assert_eq!(play[0]["height"], 804);
    assert!(play[0].get("width").is_none());
    assert_eq!(play[1]["is_original"], false);
    assert_eq!(play[1]["width"], 3840);
    assert!(play[1].get("media_id").is_none());
    assert!(play[1].get("height").is_none());
    assert_eq!(
        play[2],
        json!({
            "label": "1080p", "url": "", "available": false,
            "reason": "media link not ready; refresh to retry"
        })
    );
}

#[test]
fn legacy_download_fallback_keeps_its_four_fields() {
    let url = "https://example.invalid/download";
    let expected =
        vec![json!({"label": "Original", "url": url, "available": true, "reason": null})];
    for file in [
        json!({"name": "movie", "web_content_link": url}),
        json!({"name": "movie", "web_content_link": url, "medias": []}),
    ] {
        assert_eq!(rows(file), expected);
    }
}

#[test]
fn permissions_and_unavailable_reasons_survive_metadata_projection() {
    let play = rows(
        json!({"name": "movie", "web_content_link": "download", "medias": [
            {"media_id": "hidden", "is_origin": true, "is_visible": false, "link": {"url": "hidden"}},
            {"media_id": "quota", "media_name": "HD", "need_more_quota": true, "link": {"url": "blocked"}},
            {"media_id": "pending", "media_name": "HD"},
        ]}),
    );
    assert_eq!(
        play,
        vec![
            json!({"media_id": "quota", "label": "HD", "url": "blocked",
               "available": false, "reason": "additional playback quota required"}),
            json!({"media_id": "pending", "label": "HD", "url": "",
               "available": false, "reason": "media link not ready; refresh to retry"}),
        ]
    );
}
