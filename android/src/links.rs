use crate::pikpak::FileInfoResponse;
use serde_json::{Value, json};

pub(super) fn play(info: &FileInfoResponse) -> Vec<Value> {
    info.play_options_with_media()
        .map(|(option, media)| {
            let mut link = json!({
                "label": option.display_label(),
                "url": option.url,
                "available": option.available,
                "reason": option.unavailable_reason,
            });
            let Some(media) = media else { return link };
            if let Some(id) = media.media_id.as_deref().filter(|id| !id.trim().is_empty()) {
                link["media_id"] = json!(id);
            }
            if let Some(original) = media.is_origin {
                link["is_original"] = json!(original);
            }
            if let Some(video) = &media.video {
                for (key, dimension) in [("width", video.width), ("height", video.height)] {
                    if let Some(pixels) = dimension
                        .and_then(|d| i32::try_from(d).ok())
                        .filter(|d| *d > 0)
                    {
                        link[key] = json!(pixels);
                    }
                }
            }
            link
        })
        .collect()
}

#[cfg(test)]
mod tests;
