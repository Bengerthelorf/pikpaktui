use anyhow::{Result, ensure};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::{IndexStore, get, presentation_checkpoint};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum View {
    Tree,
    Largest,
    EmptyFolders,
}

#[derive(Deserialize)]
pub(crate) struct SpaceQuery {
    parent: String,
    view: View,
    limit: usize,
    #[serde(default)]
    offset: usize,
    snapshot: Option<String>,
}

impl SpaceQuery {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!((1..=100).contains(&self.limit), "invalid space page limit");
        ensure!(
            self.offset <= i64::MAX as usize,
            "invalid space page offset"
        );
        ensure!(
            self.offset == 0 || self.snapshot.is_some(),
            "space pagination needs a snapshot"
        );
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Coverage {
    Complete,
    Partial,
    Unknown,
}

#[derive(Serialize)]
struct SpaceRow {
    id: String,
    parent: String,
    name: String,
    folder: bool,
    bytes: String,
    empty: bool,
}

#[derive(Serialize)]
pub(crate) struct SpacePage {
    coverage: Coverage,
    bytes: Option<String>,
    empty: Option<bool>,
    indexed_at: Option<i64>,
    snapshot: Option<String>,
    snapshot_changed: bool,
    next: Option<usize>,
    rows: Vec<SpaceRow>,
}

impl SpacePage {
    pub(crate) fn unknown() -> Self {
        Self {
            coverage: Coverage::Unknown,
            bytes: None,
            empty: None,
            indexed_at: None,
            snapshot: None,
            snapshot_changed: false,
            next: None,
            rows: Vec::new(),
        }
    }
}

// Walk from a verified directory through directory edges only. UNION visits
// every ID once, independently of duplicate references in a listing.
const SUBTREE: &str = "
    WITH RECURSIVE reachable(id) AS (
        SELECT ?1
        UNION
        SELECT child.id FROM reachable
        JOIN items parent ON parent.id=reachable.id AND parent.folder=1
        JOIN items child ON child.parent=parent.id
    )
";

impl IndexStore {
    pub(in crate::pikpak) fn mobile_space(&self, query: &SpaceQuery) -> Result<SpacePage> {
        let tx = self.0.unchecked_transaction()?;
        let mut page = SpacePage::unknown();
        if !super::has_schema(&tx)? {
            return Ok(page);
        }
        let Some(stats) = get(&tx, &query.parent)? else {
            return Ok(page);
        };
        page.bytes = Some(stats.total_size_bytes.to_string());
        page.empty = Some(stats.is_empty);
        page.coverage = Coverage::Partial;
        let Some(checkpoint) = presentation_checkpoint(&tx)? else {
            return Ok(page);
        };
        let Some(snapshot) = mobile_revision(&tx)? else {
            return Ok(page);
        };
        page.coverage = Coverage::Complete;
        page.indexed_at = Some(checkpoint.checked_at);
        page.snapshot_changed = query
            .snapshot
            .as_ref()
            .is_some_and(|expected| *expected != snapshot);
        page.snapshot = Some(snapshot);
        if page.snapshot_changed {
            return Ok(page);
        }
        let rows = match query.view {
            View::Tree => "
                SELECT id,parent,name,folder,total,folder=1 AND children=0
                FROM items WHERE parent=?1 AND id<>''
                ORDER BY length(total) DESC,total DESC,id LIMIT ?2 OFFSET ?3
            "
            .to_owned(),
            View::Largest | View::EmptyFolders => {
                let filter = match query.view {
                    View::Largest => "folder=0 ORDER BY length(i.size) DESC,i.size DESC,i.id",
                    _ => "folder=1 AND children=0 ORDER BY i.name COLLATE NOCASE,i.id",
                };
                format!(
                    "{SUBTREE}
                    SELECT i.id,parent,name,folder,size,folder=1 AND children=0
                    FROM reachable r JOIN items i ON i.id=r.id
                    WHERE i.id<>?1 AND {filter} LIMIT ?2 OFFSET ?3"
                )
            }
        };
        let mut stmt = tx.prepare(&rows)?;
        page.rows = stmt
            .query_map(
                params![query.parent, query.limit + 1, query.offset],
                |row| {
                    Ok(SpaceRow {
                        id: row.get(0)?,
                        parent: row.get(1)?,
                        name: row.get(2)?,
                        folder: row.get(3)?,
                        bytes: row.get(4)?,
                        empty: row.get(5)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<_>>()?;
        if page.rows.len() > query.limit {
            page.rows.truncate(query.limit);
            page.next = query.offset.checked_add(query.limit);
        }
        Ok(page)
    }
}

/// Older schema-compatible commits have aggregate statistics but no token.
pub(super) fn mobile_revision(db: &rusqlite::Connection) -> Result<Option<String>> {
    if !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='mobile_search_revision')",
        [], |row| row.get::<_, bool>(0),
    )? {
        return Ok(None);
    }
    Ok(db
        .query_row(
            "SELECT value FROM mobile_search_revision WHERE singleton=1",
            [],
            |row| row.get(0),
        )
        .optional()?)
}
