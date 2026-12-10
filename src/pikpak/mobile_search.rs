//! A bounded page from the committed whole-drive index, ordered like Android's file list.
use std::{
    cmp::Ordering,
    collections::{BinaryHeap, VecDeque},
    sync::Mutex,
};

use anyhow::{Result, ensure};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
pub(crate) enum MobileFileSort {
    #[default]
    Name,
    Created,
    Recent,
    ContentModified,
    Kind,
    Size,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
pub(crate) struct MobileSearchQuery {
    pub query: String,
    #[serde(default)]
    pub sort: MobileFileSort,
    #[serde(default)]
    pub descending: bool,
    #[serde(default)]
    pub folder_stats: bool,
    #[serde(default = "page_size")]
    pub limit: usize,
    pub after: Option<MobileSearchFile>,
}

fn page_size() -> usize {
    300
}

impl MobileSearchQuery {
    pub(super) fn validate(&self) -> Result<()> {
        self.validate_paging()?;
        ensure!(!self.query.trim().is_empty(), "search query is empty");
        Ok(())
    }

    fn validate_paging(&self) -> Result<()> {
        ensure!(
            (1..=page_size()).contains(&self.limit),
            "search page limit must be between 1 and 300"
        );
        if let Some(cursor) = &self.after {
            ensure!(!cursor.id.is_empty(), "missing search cursor ID");
        }
        Ok(())
    }
}

#[derive(Deserialize)]
pub(crate) struct MobileFilteredSearchQuery {
    #[serde(flatten)]
    pub search: MobileSearchQuery,
    #[serde(default)]
    pub filters: MobileSearchFilters,
    pub snapshot: Option<String>,
}

impl MobileFilteredSearchQuery {
    pub(super) fn validate(&self) -> Result<()> {
        self.search.validate_paging()?;
        ensure!(
            self.search.after.is_none() || self.snapshot.is_some(),
            "a filtered cursor needs its snapshot"
        );
        if let Some(snapshot) = &self.snapshot {
            ensure!(
                snapshot.len() == 32 && snapshot.bytes().all(|b| b.is_ascii_hexdigit()),
                "invalid search snapshot"
            );
        }
        ensure!(
            !self.search.query.trim().is_empty() || self.filters.is_active(),
            "search needs text or a filter"
        );
        self.filters.bounds()?;
        Ok(())
    }
}

#[derive(Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct MobileSearchFilters {
    #[serde(default)]
    types: Vec<MobileSearchType>,
    #[serde(default)]
    directories_only: bool,
    min_bytes: Option<String>,
    max_bytes: Option<String>,
    time: Option<MobileSearchTime>,
    pub scope: Option<MobileSearchScope>,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct MobileSearchScope {
    pub parent: String,
    #[serde(default)]
    recursive: bool,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
enum SearchTimeField {
    Created,
    Modified,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct MobileSearchTime {
    field: SearchTimeField,
    from: Option<String>,
    through: Option<String>,
}

#[derive(Default)]
struct FilterBounds {
    min_bytes: Option<u64>,
    max_bytes: Option<u64>,
    time: Option<(SearchTimeField, Option<i128>, Option<i128>)>,
}

impl MobileSearchFilters {
    fn is_active(&self) -> bool {
        !self.types.is_empty()
            || self.directories_only
            || self.min_bytes.is_some()
            || self.max_bytes.is_some()
            || self.time.is_some()
            || self.scope.is_some()
    }

    fn bounds(&self) -> Result<FilterBounds> {
        fn bytes(raw: Option<&str>) -> Result<Option<u64>> {
            raw.map(|value| {
                ensure!(
                    !value.is_empty() && value.bytes().all(|c| c.is_ascii_digit()),
                    "invalid byte bound"
                );
                Ok(value.parse()?)
            })
            .transpose()
        }
        fn stamp(raw: Option<&str>) -> Result<Option<i128>> {
            raw.map(|value| {
                instant(value).ok_or_else(|| anyhow::anyhow!("invalid timestamp bound"))
            })
            .transpose()
        }
        let min_bytes = bytes(self.min_bytes.as_deref())?;
        let max_bytes = bytes(self.max_bytes.as_deref())?;
        ensure!(
            !matches!((min_bytes, max_bytes), (Some(lo), Some(hi)) if lo > hi),
            "inverted byte range"
        );
        let time = if let Some(time) = &self.time {
            let from = stamp(time.from.as_deref())?;
            let through = stamp(time.through.as_deref())?;
            ensure!(from.is_some() || through.is_some(), "time range is empty");
            ensure!(
                !matches!((from, through), (Some(lo), Some(hi)) if lo > hi),
                "inverted time range"
            );
            Some((time.field, from, through))
        } else {
            None
        };
        Ok(FilterBounds {
            min_bytes,
            max_bytes,
            time,
        })
    }

    fn matches(
        &self,
        bounds: &FilterBounds,
        row: &rusqlite::Row<'_>,
        name: &str,
        folder: bool,
    ) -> Result<bool> {
        if self.directories_only && !folder
            || !self.types.is_empty() && !self.types.contains(&category(name, folder))
        {
            return Ok(false);
        }
        if bounds.min_bytes.is_some() || bounds.max_bytes.is_some() {
            let size = row
                .get_ref(if folder { 9 } else { 4 })?
                .as_str_or_null()?
                .and_then(|value| value.parse::<u64>().ok());
            if !size.is_some_and(|value| {
                bounds.min_bytes.is_none_or(|lo| value >= lo)
                    && bounds.max_bytes.is_none_or(|hi| value <= hi)
            }) {
                return Ok(false);
            }
        }
        if let Some((field, from, through)) = bounds.time {
            let column = match field {
                SearchTimeField::Created => 5,
                SearchTimeField::Modified => 6,
            };
            let value = row.get_ref(column)?.as_str_or_null()?.and_then(instant);
            if !value.is_some_and(|value| {
                from.is_none_or(|lo| value >= lo) && through.is_none_or(|hi| value <= hi)
            }) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum MobileKind {
    File,
    Folder,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct MobileFolderStats {
    // Decimal strings preserve the API's full unsigned byte range on the JVM.
    bytes: String,
    modified_at: Option<String>,
    is_empty: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct MobileSearchFile {
    pub id: String,
    pub name: String,
    pub kind: MobileKind,
    #[serde(default)]
    pub parent_id: String,
    pub size: Option<String>,
    #[serde(default)]
    pub created_time: String,
    #[serde(default)]
    pub modified_time: String,
    #[serde(default)]
    pub starred: bool,
    pub thumbnail_link: Option<String>,
    pub folder_stats: Option<MobileFolderStats>,
}

#[derive(Clone, Serialize)]
pub(crate) struct MobileSearchPage {
    pub checked_at: i64,
    pub files: Vec<MobileSearchFile>,
    pub count: u64,
    pub has_next: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_changed: Option<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
enum MobileSearchType {
    Folder,
    Video,
    Image,
    Audio,
    Text,
    Document,
}

fn category(name: &str, folder: bool) -> MobileSearchType {
    if folder {
        return MobileSearchType::Folder;
    }
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    let lowercase;
    let ext = if ext.bytes().any(|byte| byte.is_ascii_uppercase()) {
        lowercase = ext.to_ascii_lowercase();
        &lowercase
    } else {
        ext
    };
    match ext {
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "m4v" | "ts" | "rmvb" | "flv" => {
            MobileSearchType::Video
        }
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "heic" | "avif" => {
            MobileSearchType::Image
        }
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "aac" | "opus" => MobileSearchType::Audio,
        "txt" | "md" | "csv" | "json" | "xml" | "yaml" | "yml" | "log" | "srt" | "ass" | "ini"
        | "toml" => MobileSearchType::Text,
        _ => MobileSearchType::Document,
    }
}

fn instant(stamp: &str) -> Option<i128> {
    OffsetDateTime::parse(stamp, &Rfc3339)
        .ok()
        .map(|t| t.unix_timestamp_nanos())
}

// Java/Kotlin's equalsIgnoreCase uses simple single-character case conversions.
// Unlike full string lowercasing, this matches final sigma and dotted/dotless I.
fn search_fold(text: &str) -> String {
    text.chars()
        .map(|ch| {
            let mut upper = ch.to_uppercase();
            let first = upper.next().unwrap_or(ch);
            let upper = if upper.next().is_none() { first } else { ch };
            upper.to_lowercase().next().unwrap_or(upper)
        })
        .collect()
}

fn name_matches(name: &str, folded: &str) -> bool {
    if folded.is_empty() {
        return true;
    }
    if name.is_ascii() && folded.is_ascii() {
        return name
            .as_bytes()
            .windows(folded.len())
            .any(|part| part.eq_ignore_ascii_case(folded.as_bytes()));
    }
    search_fold(name).contains(folded)
}

struct Ranked {
    file: MobileSearchFile,
    sort: MobileFileSort,
    descending: bool,
    numeric: Option<i128>,
    // Java String.compareTo uses UTF-16 code units, including for astral characters.
    folded_name: Vec<u16>,
}

impl Ranked {
    fn new(file: MobileSearchFile, options: &MobileSearchQuery) -> Self {
        let folder = file.kind == MobileKind::Folder;
        let stats = file.folder_stats.as_ref().filter(|_| options.folder_stats);
        let numeric = match options.sort {
            MobileFileSort::Created => instant(&file.created_time),
            MobileFileSort::Recent => instant(&file.modified_time),
            MobileFileSort::ContentModified if folder => stats
                .and_then(|s| s.modified_at.as_deref())
                .and_then(instant),
            MobileFileSort::ContentModified => instant(&file.modified_time),
            MobileFileSort::Kind => Some((category(&file.name, folder) as u8).into()),
            MobileFileSort::Size => {
                let size = if folder {
                    stats.map(|s| s.bytes.as_str())
                } else {
                    file.size.as_deref()
                };
                size.and_then(|s| s.parse::<u64>().ok()).map(i128::from)
            }
            MobileFileSort::Name => None,
        };
        let folded_name = file.name.to_lowercase().encode_utf16().collect();
        Self {
            file,
            sort: options.sort,
            descending: options.descending,
            numeric,
            folded_name,
        }
    }
}

impl Ord for Ranked {
    fn cmp(&self, other: &Self) -> Ordering {
        let direction = |order: Ordering| {
            if self.descending {
                order.reverse()
            } else {
                order
            }
        };
        let primary = if matches!(self.sort, MobileFileSort::Name) {
            (other.file.kind == MobileKind::Folder)
                .cmp(&(self.file.kind == MobileKind::Folder))
                .then_with(|| direction(self.folded_name.cmp(&other.folded_name)))
        } else {
            other
                .numeric
                .is_some()
                .cmp(&self.numeric.is_some())
                .then_with(|| direction(self.numeric.cmp(&other.numeric)))
                .then_with(|| {
                    if matches!(self.sort, MobileFileSort::ContentModified) {
                        let unknown = |file: &MobileSearchFile| {
                            file.kind == MobileKind::Folder && file.folder_stats.is_none()
                        };
                        unknown(&self.file).cmp(&unknown(&other.file))
                    } else {
                        Ordering::Equal
                    }
                })
        };
        primary
            .then_with(|| self.folded_name.cmp(&other.folded_name))
            .then_with(|| {
                self.file
                    .id
                    .encode_utf16()
                    .cmp(other.file.id.encode_utf16())
            })
    }
}
impl PartialOrd for Ranked {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Ranked {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Ranked {}

pub(super) fn page(
    db: &Connection,
    query: &MobileSearchQuery,
    checked_at: i64,
) -> Result<MobileSearchPage> {
    page_rows(db, query, None, checked_at, false)
}

pub(super) fn filtered_page(
    db: &Connection,
    query: &MobileFilteredSearchQuery,
    checked_at: i64,
    snapshot: String,
) -> Result<MobileSearchPage> {
    let changed = query
        .snapshot
        .as_deref()
        .is_some_and(|expected| expected != snapshot);
    let mut page = if let Some(path) = db.path().filter(|path| !path.is_empty())
        && query.search.after.is_none()
    {
        filtered_first_page(db, path, query, checked_at, &snapshot)?
    } else {
        page_rows(db, &query.search, Some(&query.filters), checked_at, changed)?
    };
    page.snapshot = Some(snapshot);
    page.snapshot_changed = Some(changed);
    Ok(page)
}

struct FirstPage {
    index_path: String,
    snapshot: String,
    query: MobileSearchQuery,
    filters: MobileSearchFilters,
    page: MobileSearchPage,
}

// First pages of saved searches can be reopened repeatedly. Key each bounded
// entry by the per-account DB path and the revision read in this transaction.
static FIRST_PAGES: Mutex<VecDeque<FirstPage>> = Mutex::new(VecDeque::new());
const FIRST_PAGE_CAPACITY: usize = 4;

fn filtered_first_page(
    db: &Connection,
    path: &str,
    query: &MobileFilteredSearchQuery,
    checked_at: i64,
    snapshot: &str,
) -> Result<MobileSearchPage> {
    {
        let mut pages = FIRST_PAGES
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let matching = pages.iter().position(|entry| {
            entry.index_path == path
                && entry.snapshot == snapshot
                && entry.query == query.search
                && entry.filters == query.filters
        });
        if let Some(entry) = matching.and_then(|position| pages.remove(position)) {
            let page = entry.page.clone();
            pages.push_front(entry);
            return Ok(page);
        }
    }
    let page = page_rows(db, &query.search, Some(&query.filters), checked_at, false)?;
    let mut pages = FIRST_PAGES
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    pages.retain(|entry| {
        entry.index_path == path
            && entry.snapshot == snapshot
            && (entry.query != query.search || entry.filters != query.filters)
    });
    if pages.len() == FIRST_PAGE_CAPACITY {
        pages.pop_back();
    }
    pages.push_front(FirstPage {
        index_path: path.to_owned(),
        snapshot: snapshot.to_owned(),
        query: query.search.clone(),
        filters: query.filters.clone(),
        page: page.clone(),
    });
    Ok(page)
}

fn page_rows(
    db: &Connection,
    query: &MobileSearchQuery,
    filters: Option<&MobileSearchFilters>,
    checked_at: i64,
    reset_cursor: bool,
) -> Result<MobileSearchPage> {
    let scope = filters.and_then(|f| f.scope.as_ref());
    let parent = scope.map_or("", |s| s.parent.as_str());
    let scope_parameter = [parent];
    let fields = "i.id,i.parent,i.name,i.folder,i.size,i.created,i.modified,i.starred,
        i.thumbnail,i.total,i.latest,i.children=0";
    let (sql, parameters) = match scope {
        Some(scope) if !scope.recursive => (
            format!("SELECT {fields} FROM items i WHERE i.parent=?1 AND i.id<>''"),
            scope_parameter.as_slice(),
        ),
        Some(_) if !parent.is_empty() => (
            // Traverse folders only, then use the parent index to emit their immediate children.
            format!("WITH RECURSIVE folders(id) AS (
                VALUES(?1) UNION ALL SELECT i.id FROM folders f
                CROSS JOIN items i ON i.parent=f.id AND i.folder=1
            ) SELECT {fields} FROM folders f CROSS JOIN items i ON i.parent=f.id"),
            scope_parameter.as_slice(),
        ),
        _ => (
            // A committed index validates every parent and rejects cycles. Rows outside
            // the drive are exactly the detached roots and their descendants.
            format!("WITH RECURSIVE detached(id) AS (
                SELECT id FROM items WHERE parent IS NULL AND id<>''
                UNION ALL SELECT i.id FROM detached d CROSS JOIN items i ON i.parent=d.id
            ) SELECT {fields} FROM items i WHERE i.id<>'' AND i.id NOT IN (SELECT id FROM detached)"),
            &[][..],
        ),
    };
    let mut stmt = db.prepare(&sql)?;
    let bounds = filters
        .map(MobileSearchFilters::bounds)
        .transpose()?
        .unwrap_or_default();
    let text = search_fold(query.query.trim());
    let mut cursor_file = if reset_cursor {
        None
    } else {
        query.after.clone()
    };
    if !query.folder_stats
        && let Some(file) = &mut cursor_file
    {
        file.folder_stats = None;
    }
    let after = cursor_file.map(|c| Ranked::new(c, query));
    let mut kept = BinaryHeap::with_capacity(query.limit);
    let (mut count, mut remaining) = (0u64, 0u64);
    let mut rows = stmt.query(rusqlite::params_from_iter(parameters))?;
    while let Some(row) = rows.next()? {
        let name = row.get_ref(2)?.as_str()?;
        if !name_matches(name, &text) {
            continue;
        }
        let folder: bool = row.get(3)?;
        if let Some(filters) = filters
            && !filters.matches(&bounds, row, name, folder)?
        {
            continue;
        }
        let folder_stats = if folder && query.folder_stats {
            Some(MobileFolderStats {
                bytes: row.get(9)?,
                modified_at: row.get(10)?,
                is_empty: row.get(11)?,
            })
        } else {
            None
        };
        let file = MobileSearchFile {
            id: row.get(0)?,
            parent_id: row.get(1)?,
            name: name.to_owned(),
            kind: if folder {
                MobileKind::Folder
            } else {
                MobileKind::File
            },
            size: row.get(4)?,
            created_time: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
            modified_time: row.get(6)?,
            starred: row.get(7)?,
            thumbnail_link: row.get(8)?,
            folder_stats,
        };
        count += 1;
        let candidate = Ranked::new(file, query);
        if after.as_ref().is_some_and(|c| candidate <= *c) {
            continue;
        }
        remaining += 1;
        if kept.len() < query.limit {
            kept.push(candidate);
        } else if let Some(mut worst) = kept.peek_mut()
            && candidate < *worst
        {
            *worst = candidate;
        }
    }
    let has_next = remaining > kept.len() as u64;
    let files = kept.into_sorted_vec().into_iter().map(|r| r.file).collect();
    Ok(MobileSearchPage {
        checked_at,
        files,
        count,
        has_next,
        snapshot: None,
        snapshot_changed: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(
        id: &str,
        name: &str,
        kind: &str,
        size: &str,
        created: &str,
        modified: &str,
    ) -> MobileSearchFile {
        serde_json::from_value(json!({
            "id":id,"name":name,"kind":kind,"size":size,"created_time":created,"modified_time":modified
        })).unwrap()
    }

    #[test]
    fn mobile_sort_matches_folder_placement_missing_values_and_direction() {
        let earlier = "2026-11-02T01:00:00+01:00";
        let later = "2026-11-02T00:00:00.010Z";
        let mut folder = row("f", "zz", "Folder", "0", earlier, "missing");
        folder.folder_stats = Some(MobileFolderStats {
            bytes: "18446744073709551615".into(),
            modified_at: Some(later.into()),
            is_empty: false,
        });
        let files = [
            row("z", "A.mp4", "File", "12", later, earlier),
            row("a", "a.mp4", "File", "12", "", earlier),
            row("t", "note.TXT", "File", "0", earlier, later),
            folder,
        ];

        let cases = [
            ("Name", false, true, "fazt"),
            ("Name", true, true, "ftaz"),
            ("Size", true, true, "fazt"),
            ("Size", false, true, "tazf"),
            ("Size", true, false, "aztf"),
            ("Kind", true, true, "tazf"),
            ("Recent", false, true, "aztf"),
            ("Recent", true, true, "tazf"),
            ("Created", true, true, "ztfa"),
            ("Created", false, true, "tfza"),
            ("ContentModified", true, true, "tfaz"),
        ];
        for (sort, descending, folder_stats, expected) in cases {
            let options: MobileSearchQuery = serde_json::from_value(json!({"query":"x","sort":sort,"descending":descending,"folder_stats":folder_stats})).unwrap();
            let mut ranked: Vec<_> = files
                .iter()
                .cloned()
                .map(|file| Ranked::new(file, &options))
                .collect();
            ranked.sort_unstable();
            let ids: String = ranked.into_iter().map(|f| f.file.id).collect();
            assert_eq!(
                ids, expected,
                "{sort}, descending={descending}, stats={folder_stats}"
            );
        }
    }

    #[test]
    fn android_name_matching_and_sorting_handle_unicode() {
        assert_eq!(search_fold("İstanbul"), search_fold("ıSTANBUL"));
        assert_eq!(search_fold("Σςσ"), search_fold("σσσ"));
        assert_ne!(search_fold("ß"), search_fold("ss"));
        let options: MobileSearchQuery = serde_json::from_value(json!({"query":"a"})).unwrap();
        let utf16_first = Ranked::new(row("1", "😀", "File", "1", "", ""), &options);
        let utf16_second = Ranked::new(row("2", "\u{e000}", "File", "1", "", ""), &options);
        assert!(utf16_first < utf16_second);
    }
}
