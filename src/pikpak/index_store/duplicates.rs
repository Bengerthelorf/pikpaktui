//! Android duplicate scans use the same committed, account-scoped index as search.
use std::sync::atomic::AtomicBool;

use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::{IndexStore, presentation_checkpoint};
use crate::pikpak::{
    FileInfoResponse, FolderStatsError, UnsupportedIndex, folder_stats::check_cancelled,
};

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS mobile_duplicate_revision (
        singleton INTEGER PRIMARY KEY CHECK(singleton=1), revision TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS mobile_duplicate_files (
        id TEXT PRIMARY KEY NOT NULL, parent TEXT NOT NULL, name TEXT NOT NULL,
        path TEXT NOT NULL, size TEXT NOT NULL, modified TEXT NOT NULL,
        same_name INTEGER NOT NULL, sized INTEGER NOT NULL, state TEXT NOT NULL, gcid TEXT,
        checked INTEGER
    ) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS mobile_duplicate_pending ON mobile_duplicate_files(state, id);
    CREATE INDEX IF NOT EXISTS mobile_duplicate_hash ON mobile_duplicate_files(gcid, size);
    CREATE INDEX IF NOT EXISTS mobile_duplicate_name ON mobile_duplicate_files(name COLLATE NOCASE);
";

// Reachability is required: a descendant of a detached folder may still be indexed.
const CANDIDATES: &str = "
    WITH RECURSIVE dirs(id, path) AS (
        SELECT '', '' UNION ALL
        SELECT i.id, d.path || '/' || i.name FROM dirs d
        JOIN items i ON i.parent=d.id WHERE i.folder=1
    ), files AS MATERIALIZED (
        SELECT i.id,i.parent,i.name,d.path || '/' || i.name AS path,i.size,i.modified
        FROM dirs d JOIN items i ON i.parent=d.id WHERE i.folder=0
    ), sizes AS (
        SELECT size FROM files GROUP BY size HAVING COUNT(*) > 1
    ), names AS (
        SELECT name FROM files GROUP BY name COLLATE NOCASE HAVING COUNT(*) > 1
    )
    INSERT INTO next_duplicate_files
    SELECT f.id,f.parent,f.name,f.path,f.size,f.modified,
        n.name IS NOT NULL,s.size IS NOT NULL,
        CASE WHEN s.size IS NULL THEN 'name_only' ELSE COALESCE(old.state,'pending') END,
        CASE WHEN s.size IS NOT NULL THEN old.gcid END,
        CASE WHEN s.size IS NOT NULL THEN old.checked END
    FROM files f
    LEFT JOIN sizes s ON s.size=f.size
    LEFT JOIN names n ON n.name=f.name COLLATE NOCASE
    LEFT JOIN mobile_duplicate_files old ON old.id=f.id AND old.parent=f.parent
       AND old.name=f.name AND old.size=f.size AND old.modified=f.modified
       AND old.checked >= ?1 AND old.sized=1
    WHERE s.size IS NOT NULL OR n.name IS NOT NULL;
";

#[derive(Serialize)]
pub(crate) struct DuplicateProgress {
    snapshot: String,
    candidates: usize,
    remaining: usize,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct DuplicateKey {
    pub gcid: String,
    pub size: String,
}

#[derive(Deserialize)]
pub(crate) struct DuplicateQuery {
    pub snapshot: String,
    #[serde(default)]
    pub offset: usize,
    pub limit: usize,
    #[serde(default)]
    pub review: bool,
    pub group: Option<DuplicateKey>,
}

#[derive(Serialize)]
pub(crate) struct DuplicatePage {
    groups: Vec<DuplicateGroup>,
    files: Vec<DuplicateFile>,
    total: usize,
    next: Option<usize>,
}

#[derive(Serialize)]
struct DuplicateGroup {
    #[serde(flatten)]
    key: DuplicateKey,
    count: usize,
}

#[derive(Serialize)]
struct DuplicateFile {
    id: String,
    parent: String,
    name: String,
    path: String,
    size: String,
    modified: String,
    gcid: Option<String>,
    reason: Option<String>,
}

impl DuplicateFile {
    fn row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            parent: row.get(1)?,
            name: row.get(2)?,
            path: row.get(3)?,
            size: row.get(4)?,
            modified: row.get(5)?,
            gcid: row.get(6)?,
            reason: row.get(7)?,
        })
    }

    fn check_info(&self, info: &FileInfoResponse) -> (&'static str, Option<String>) {
        if info.id.as_deref() != Some(&self.id)
            || info.parent_id.as_deref().unwrap_or_default() != self.parent
            || info.name != self.name
            || !info
                .kind
                .as_ref()
                .is_some_and(|kind| kind.to_ascii_lowercase().ends_with("file"))
            || info
                .phase
                .as_ref()
                .is_some_and(|phase| phase != "PHASE_TYPE_COMPLETE")
            || info
                .size
                .as_deref()
                .and_then(|size| size.parse::<u64>().ok())
                != self.size.parse::<u64>().ok()
            || !info
                .modified_time
                .as_deref()
                .is_some_and(|modified| equal_modified(&self.modified, modified))
        {
            return ("changed", None);
        }
        match info.hash.as_deref().and_then(normalize_gcid) {
            Some(hash) => ("valid", Some(hash)),
            None => ("missing", None),
        }
    }
}

pub(super) fn normalize_gcid(value: &str) -> Option<String> {
    (value.len() == 40
        && value.bytes().all(|b| b.is_ascii_hexdigit())
        && value.bytes().any(|b| b != b'0'))
    .then(|| value.to_ascii_uppercase())
}

fn equal_modified(a: &str, b: &str) -> bool {
    let a = OffsetDateTime::parse(a, &Rfc3339);
    let b = OffsetDateTime::parse(b, &Rfc3339);
    matches!((a, b), (Ok(a), Ok(b)) if a == b)
}

const FIELDS: &str = "id,parent,name,path,size,modified,gcid";
const GROUPS: &str = "
    WITH groups AS (
        SELECT gcid,SIZE as size,COUNT(*) AS count
        FROM mobile_duplicate_files WHERE state='valid' GROUP BY gcid
        HAVING MIN(size)=MAX(size) AND COUNT(*)>1
    )";
const REVIEW: &str = "
    WITH report AS (
        SELECT f.*,
            CASE
                WHEN f.state!='valid' THEN f.state
                WHEN EXISTS(SELECT 1 FROM mobile_duplicate_files h WHERE h.gcid=f.gcid AND h.size!=f.size)
                  THEN 'hash_conflict'
                WHEN f.same_name AND EXISTS(
                    SELECT 1 FROM mobile_duplicate_files n WHERE n.id!=f.id AND n.name=f.name COLLATE NOCASE
                    AND (n.size!=f.size OR n.gcid IS NOT f.gcid))
                  THEN 'name_only'
            END AS reason
        FROM mobile_duplicate_files f
    )";

impl IndexStore {
    // Materialize the candidates once. Every completed lookup commits independently,
    // so cancel, process death or a stale index never publish half a result page.
    pub(in crate::pikpak) fn duplicate_scan<G>(
        &mut self,
        cancelled: &AtomicBool,
        limit: usize,
        verify: impl Fn(&str) -> Result<FileInfoResponse>,
        guard: impl Fn() -> Result<G>,
    ) -> Result<DuplicateProgress> {
        ensure!((1..=8).contains(&limit), "invalid duplicate scan batch");
        let snapshot = self.prepare_duplicates(cancelled, &guard)?;
        let candidates = self.0.prepare(&format!(
            "SELECT {FIELDS},NULL FROM mobile_duplicate_files WHERE state='pending' ORDER BY id LIMIT ?1"
        ))?.query_map([limit], DuplicateFile::row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        for file in candidates {
            check_cancelled(cancelled)?;
            let info = verify(&file.id)?;
            check_cancelled(cancelled)?;
            let (state, hash) = file.check_info(&info);
            let tx = self
                .0
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            check_revision(&tx, &snapshot)?;
            tx.execute(
                "UPDATE mobile_duplicate_files SET state=?1,gcid=?2,checked=unixepoch()
                 WHERE id=?3 AND state='pending'",
                params![state, hash, file.id],
            )?;
            let _session = guard()?;
            check_cancelled(cancelled)?;
            tx.commit()?;
        }
        let tx = self.0.unchecked_transaction()?;
        check_revision(&tx, &snapshot)?;
        let (candidates, remaining) = tx.query_row(
            "SELECT COUNT(*),COUNT(*) FILTER (WHERE state='pending') FROM mobile_duplicate_files",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(DuplicateProgress {
            snapshot,
            candidates,
            remaining,
        })
    }

    fn prepare_duplicates<G>(
        &mut self,
        cancelled: &AtomicBool,
        guard: impl FnOnce() -> Result<G>,
    ) -> Result<String> {
        check_cancelled(cancelled)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let snapshot = index_revision(&tx)?;
        tx.execute_batch(SCHEMA)?;
        let previous: Option<String> = tx
            .query_row(
                "SELECT revision FROM mobile_duplicate_revision WHERE singleton=1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if previous.as_deref() != Some(&snapshot) {
            tx.execute_batch("CREATE TEMP TABLE next_duplicate_files AS SELECT * FROM mobile_duplicate_files WHERE 0;")?;
            // Keep recently checked identical entries across checkpoint revision changes.
            tx.execute(
                CANDIDATES,
                [OffsetDateTime::now_utc().unix_timestamp() - 86400],
            )?;
            tx.execute_batch(
                "DELETE FROM mobile_duplicate_files;
                 INSERT INTO mobile_duplicate_files SELECT * FROM next_duplicate_files;
                 DROP TABLE next_duplicate_files;",
            )?;
            tx.execute(
                "INSERT OR REPLACE INTO mobile_duplicate_revision VALUES(1,?1)",
                [&snapshot],
            )?;
        }
        check_cancelled(cancelled)?;
        let _session = guard()?;
        tx.commit()?;
        Ok(snapshot)
    }

    pub(in crate::pikpak) fn duplicate_page(
        &self,
        query: &DuplicateQuery,
    ) -> Result<DuplicatePage> {
        ensure!(
            (1..=100).contains(&query.limit) && query.offset <= i64::MAX as usize,
            "invalid duplicate page"
        );
        ensure!(
            !query.review || query.group.is_none(),
            "invalid duplicate page scope"
        );
        let tx = self.0.unchecked_transaction()?;
        check_revision(&tx, &query.snapshot)?;
        let pending: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM mobile_duplicate_files WHERE state='pending')",
            [],
            |r| r.get(0),
        )?;
        ensure!(!pending, "duplicate scan is incomplete");
        let mut groups = Vec::new();
        let mut files = Vec::new();
        let total: usize;
        if let Some(key) = &query.group {
            ensure!(
                normalize_gcid(&key.gcid).as_ref() == Some(&key.gcid)
                    && key.size.parse::<u64>().is_ok(),
                "invalid duplicate key"
            );
            total = tx.query_row(
                &format!("{GROUPS} SELECT count FROM groups WHERE gcid=?1 AND size=?2"),
                params![key.gcid, key.size],
                |row| row.get(0),
            )?;
            files = tx
                .prepare(&format!(
                    "SELECT {FIELDS},NULL FROM mobile_duplicate_files WHERE gcid=?1 AND size=?2
                 ORDER BY path COLLATE NOCASE,id LIMIT ?3 OFFSET ?4"
                ))?
                .query_map(
                    params![key.gcid, key.size, query.limit, query.offset],
                    DuplicateFile::row,
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?;
        } else if query.review {
            total = tx.query_row(
                &format!("{REVIEW} SELECT COUNT(*) FROM report WHERE reason IS NOT NULL"),
                [],
                |r| r.get(0),
            )?;
            files = tx
                .prepare(&format!(
                    "{REVIEW} SELECT {FIELDS},reason FROM report WHERE reason IS NOT NULL
                 ORDER BY path COLLATE NOCASE,id LIMIT ?1 OFFSET ?2"
                ))?
                .query_map(params![query.limit, query.offset], DuplicateFile::row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
        } else {
            total = tx.query_row(&format!("{GROUPS} SELECT COUNT(*) FROM groups"), [], |r| {
                r.get(0)
            })?;
            groups = tx
                .prepare(&format!(
                    "{GROUPS} SELECT gcid,size,count FROM groups
                 ORDER BY length(size) DESC,size DESC,gcid LIMIT ?1 OFFSET ?2"
                ))?
                .query_map(params![query.limit, query.offset], |row| {
                    Ok(DuplicateGroup {
                        key: DuplicateKey {
                            gcid: row.get(0)?,
                            size: row.get(1)?,
                        },
                        count: row.get(2)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
        }
        let end = query.offset.saturating_add(query.limit);
        let next = (end < total).then_some(end);
        Ok(DuplicatePage {
            groups,
            files,
            total,
            next,
        })
    }
}

fn index_revision(db: &Connection) -> Result<String> {
    ensure!(
        presentation_checkpoint(db)?.is_some(),
        UnsupportedIndex::MissingBaseline
    );
    Ok(db.query_row(
        "SELECT value FROM mobile_search_revision WHERE singleton=1",
        [],
        |r| r.get(0),
    )?)
}

fn check_revision(db: &Connection, snapshot: &str) -> Result<()> {
    ensure!(index_revision(db)? == snapshot, FolderStatsError::Cancelled);
    let saved: String = db.query_row(
        "SELECT revision FROM mobile_duplicate_revision WHERE singleton=1",
        [],
        |r| r.get(0),
    )?;
    ensure!(saved == snapshot, FolderStatsError::Cancelled);
    Ok(())
}
