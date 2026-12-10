use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::HashSet;

const MAX_ENTRIES: usize = 500;
const MAX_DEPTH: usize = 24;

pub(super) fn resource_preview(data: &Value) -> Result<Value> {
    let listing = data.get("list").unwrap_or(data);
    let roots = listing["resources"]
        .as_array()
        .context("resource preview is missing its list")?;
    let mut count = 0;
    let mut incomplete = remaining(data) || remaining(listing) || roots.len() >= MAX_ENTRIES;
    let roots = preview_entries(roots, 0, &mut count, &mut incomplete)?;
    Ok(json!({"entries": roots, "incomplete": incomplete}))
}

fn remaining(value: &Value) -> bool {
    ["next_page_token", "nextPageToken"]
        .iter()
        .any(|key| value[key].as_str().is_some_and(|token| !token.is_empty()))
        || ["has_more", "hasMore", "truncated"]
            .iter()
            .any(|key| value[key].as_bool() == Some(true))
}

fn preview_entries(
    source: &[Value],
    depth: usize,
    count: &mut usize,
    incomplete: &mut bool,
) -> Result<Vec<Value>> {
    let mut entries = Vec::new();
    for item in source {
        if *count >= MAX_ENTRIES || depth >= MAX_DEPTH {
            *incomplete = true;
            break;
        }
        let name = item["name"]
            .as_str()
            .filter(|name| !name.trim().is_empty())
            .context("resource preview returned an unnamed item")?;
        *count += 1;
        let children = item["dir"]["resources"].as_array();
        let advertised = item["file_count"].as_u64().unwrap_or(0);
        let folder = item["dir"].is_object() || advertised > 1;
        if remaining(item) || remaining(&item["dir"]) || folder && children.is_none() {
            *incomplete = true;
        }
        let entries_inside = match children {
            Some(rows) => preview_entries(rows, depth + 1, count, incomplete)?,
            None => Vec::new(),
        };
        let size = item["file_size"].as_u64().or_else(|| {
            item["file_size"]
                .as_str()
                .and_then(|text| text.parse::<u64>().ok())
        });
        entries.push(json!({
            "name": name.chars().filter(|ch| !ch.is_control()).take(300).collect::<String>(),
            "size": size.map(|value| value.to_string()),
            "folder": folder,
            "entries": entries_inside,
        }));
    }
    Ok(entries)
}

pub(super) fn safe_archive_path(path: &str) -> bool {
    path.len() <= 4096
        && path.split('/').count() <= MAX_DEPTH
        && path.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part.contains(['\\', ':'])
                && !part.chars().any(char::is_control)
        })
}

pub(super) fn archive_preview(
    listing: pikpak_archive::ArchiveListing,
    directory: &str,
) -> Result<Value> {
    if listing.needs_password() {
        return Ok(
            json!({"status": if listing.status == "PASS_WORD_ERROR" { "wrong_password" } else { "password_required" }}),
        );
    }
    listing.check()?;
    if !listing.task_id.is_empty() {
        return Ok(json!({"status":"existing_task", "task":listing.task_id}));
    }
    let mut names = HashSet::new();
    let mut rows = Vec::new();
    let mut incomplete = listing.files.len() > MAX_ENTRIES;
    for item in listing.files.into_iter().take(MAX_ENTRIES) {
        let folder = item.is_folder();
        let path = if folder {
            item.path.strip_suffix('/').unwrap_or(&item.path)
        } else {
            &item.path
        };
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        if !safe_archive_path(path)
            || name != item.filename
            || parent != directory
            || !names.insert(path.to_owned())
        {
            incomplete = true;
            continue;
        }
        rows.push(json!({"path": path, "name": name, "folder": folder}));
    }
    Ok(json!({"status":"ready", "entries":rows, "incomplete":incomplete}))
}

use crate::pikpak::archive as pikpak_archive;

pub(super) fn check_archive_directory(directory: &str) -> Result<()> {
    ensure!(
        directory.is_empty() || safe_archive_path(directory),
        "invalid archive directory"
    );
    Ok(())
}
