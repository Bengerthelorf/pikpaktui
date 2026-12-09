//! A local, revision-pinned tree projection for Android's media library.
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::{CachedEntry, EntryKind, get, presentation_checkpoint};

const LIMIT: usize = 500;
const MAX_CHANGED: usize = 10_000;
const RETAIN_REVISIONS: i64 = 64;
// Root-journal values above 1 encode the subtree's delta reset revision
// plus one. They also represent present entries.
const PRESENT: i64 = 1;

// Keep user_version compatible with pre-media cores. A legacy checkpoint
// writer invalidates the journal rather than leaving a stale revision usable.
const SCHEMA: &str = "
    CREATE INDEX IF NOT EXISTS mobile_media_parent_id ON items(parent,id);
    CREATE TABLE IF NOT EXISTS mobile_media_state(
        singleton INTEGER PRIMARY KEY CHECK(singleton=1),
        epoch TEXT NOT NULL, revision INTEGER NOT NULL, managed INTEGER NOT NULL
    );
    INSERT OR IGNORE INTO mobile_media_state VALUES(1,lower(hex(randomblob(16))),0,0);
    CREATE TABLE IF NOT EXISTS mobile_media_edits(
        scope TEXT NOT NULL, id TEXT NOT NULL, revision INTEGER NOT NULL, present INTEGER NOT NULL,
        PRIMARY KEY(scope,id,revision)
    ) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS mobile_media_edit_revision ON mobile_media_edits(revision);
    CREATE TABLE IF NOT EXISTS mobile_media_reset(
        scope TEXT PRIMARY KEY, revision INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE TRIGGER IF NOT EXISTS mobile_media_legacy_insert AFTER INSERT ON checkpoint
    WHEN (SELECT managed=0 FROM mobile_media_state WHERE singleton=1) BEGIN
        UPDATE mobile_media_state SET epoch=lower(hex(randomblob(16))), revision=0 WHERE singleton=1;
        DELETE FROM mobile_media_edits;
        DELETE FROM mobile_media_reset;
    END;
    CREATE TRIGGER IF NOT EXISTS mobile_media_legacy_update AFTER UPDATE ON checkpoint
    WHEN (SELECT managed=0 FROM mobile_media_state WHERE singleton=1) BEGIN
        UPDATE mobile_media_state SET epoch=lower(hex(randomblob(16))), revision=0 WHERE singleton=1;
        DELETE FROM mobile_media_edits;
        DELETE FROM mobile_media_reset;
    END;";

pub(super) fn install(db: &Connection) -> Result<()> {
    db.execute_batch(SCHEMA)?;
    Ok(())
}

pub(super) fn installed(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='mobile_media_state')",
        [],
        |r| r.get(0),
    )?)
}

#[derive(Deserialize)]
pub(crate) struct MediaPageQuery {
    #[serde(default)]
    folder_id: String,
    revision: Option<String>,
    after: Option<String>,
    #[serde(default = "page_size")]
    limit: usize,
}

fn page_size() -> usize {
    LIMIT
}

pub(crate) enum MediaRequest {
    Version,
    Snapshot(MediaPageQuery),
    Delta {
        page: MediaPageQuery,
        from_revision: String,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Ready,
    Unavailable,
    Missing,
    ResetRequired,
}

#[derive(Serialize)]
pub(crate) struct MediaResult {
    state: State,
    revision: Option<String>,
    entries: Vec<CachedEntry>,
    removed_ids: Vec<String>,
    next_after: Option<String>,
}

impl MediaResult {
    fn new(state: State, revision: Option<String>) -> Self {
        Self {
            state,
            revision,
            entries: Vec::new(),
            removed_ids: Vec::new(),
            next_after: None,
        }
    }

    pub(crate) fn unavailable() -> Self {
        Self::new(State::Unavailable, None)
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Cursor {
    scope: String,
    revision: String,
    from: Option<String>,
    id: String,
}

// Follow primary-key lookups from an item's parent to the synthetic root.
// A detached parent's chain proves that the whole branch is unreachable.
fn scopes(db: &Connection, mut parent: Option<String>) -> Result<Vec<String>> {
    let mut scopes = Vec::new();
    let mut lookup = db.prepare_cached("SELECT parent FROM items WHERE id=?1 AND folder=1")?;
    while let Some(id) = parent {
        let root = id.is_empty();
        parent = lookup
            .query_row([&id], |row| row.get(0))
            .optional()?
            .flatten();
        scopes.push(id);
        if root {
            return Ok(scopes);
        }
        // The sync normally validates the graph. Guard corrupted databases as
        // well, including cycles with an otherwise valid parent row.
        ensure!(
            !parent.as_ref().is_some_and(|id| scopes.contains(id)),
            "cycle in cached drive index"
        );
    }
    Ok(Vec::new())
}

fn snapshot(
    db: &Connection,
    scope: &str,
    after: Option<String>,
    limit: usize,
) -> Result<Vec<CachedEntry>> {
    // The keyset cursor is the last emitted ID. Reconstruct its ancestor
    // stack once, then visit at most one page's worth of new rows. Each stack
    // frame records the last child consumed in that directory.
    let mut stack = vec![(scope.to_owned(), String::new())];
    if let Some(id) = after {
        let (parent, folder): (Option<String>, bool) = db.query_row(
            "SELECT parent,folder FROM items WHERE id=?1",
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let mut child = id;
        let mut parent = scopes(db, parent)?;
        ensure!(
            parent.iter().any(|id| id == scope),
            "invalid snapshot cursor"
        );
        let mut frames = Vec::new();
        if folder {
            frames.push((child.clone(), String::new()));
        }
        for dir in parent.drain(..) {
            let done = dir == scope;
            frames.push((dir.clone(), child));
            child = dir;
            if done {
                break;
            }
        }
        stack = frames.into_iter().rev().collect();
    }

    let mut select = db.prepare_cached(
        "SELECT id,parent,name,folder,size,created,modified,starred,thumbnail
         FROM items INDEXED BY mobile_media_parent_id WHERE parent=?1 AND id>?2 ORDER BY id",
    )?;
    let mut entries = Vec::with_capacity(limit);
    while let Some((dir, after)) = stack.last_mut() {
        let child_folder = {
            let mut children = select.query(params![dir.as_str(), after.as_str()])?;
            let mut child_folder = None;
            while let Some(row) = children.next()? {
                let child = CachedEntry::from_row(row)?;
                if child.entry.kind == EntryKind::Folder {
                    child_folder = Some(child.entry.id.clone());
                }
                entries.push(child);
                if entries.len() == limit {
                    return Ok(entries);
                }
                if child_folder.is_some() {
                    break;
                }
            }
            child_folder
        };
        if let Some(id) = child_folder {
            after.clone_from(&id);
            stack.push((id, String::new()));
        } else {
            stack.pop();
        }
    }
    Ok(entries)
}

pub(super) fn read(db: &Connection, request: MediaRequest) -> Result<MediaResult> {
    let (query, from) = match &request {
        MediaRequest::Version => (None, None),
        MediaRequest::Snapshot(page) => (Some(page), None),
        MediaRequest::Delta {
            page,
            from_revision,
        } => (Some(page), Some(from_revision.as_str())),
    };
    if let Some(query) = query {
        ensure!(
            (1..=LIMIT).contains(&query.limit),
            "media page limit must be between 1 and 500"
        );
        ensure!(
            query.after.is_none() || query.revision.is_some(),
            "a media cursor requires its revision"
        );
    }
    if presentation_checkpoint(db)?.is_none() {
        return Ok(MediaResult::unavailable());
    }
    let (epoch, revision): (String, i64) = db.query_row(
        "SELECT epoch,revision FROM mobile_media_state WHERE singleton=1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let current = format!("{epoch}:{revision}");
    let Some(query) = query else {
        return Ok(MediaResult::new(State::Ready, Some(current)));
    };
    let reset = || MediaResult::new(State::ResetRequired, Some(current.clone()));
    if query
        .revision
        .as_ref()
        .is_some_and(|wanted| wanted != &current)
    {
        return Ok(reset());
    }
    if get(db, &query.folder_id)?.is_none() {
        return Ok(if from.is_some() {
            reset()
        } else {
            MediaResult::new(State::Missing, Some(current))
        });
    }
    let after = query
        .after
        .as_ref()
        .map(|encoded| -> Result<String> {
            let cursor: Cursor = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded)?)?;
            ensure!(
                cursor.scope == query.folder_id
                    && cursor.revision == current
                    && cursor.from.as_deref() == from
                    && !cursor.id.is_empty(),
                "media cursor belongs to another request"
            );
            Ok(cursor.id)
        })
        .transpose()?;
    let mut result = MediaResult::new(State::Ready, Some(current.clone()));
    let next = if let Some(from) = from {
        let Some(base) = from
            .strip_prefix(&epoch)
            .and_then(|token| token.strip_prefix(':'))
            .and_then(|number| number.parse::<i64>().ok())
            .filter(|base| *base >= 0 && *base <= revision && revision - *base <= RETAIN_REVISIONS)
        else {
            return Ok(reset());
        };
        if base == revision {
            return Ok(result);
        }
        let scope_reset: bool = db.query_row(
            "WITH RECURSIVE ancestors(id) AS (
                 VALUES(?1) UNION ALL
                 SELECT i.parent FROM ancestors a JOIN items i ON i.id=a.id WHERE i.parent IS NOT NULL
             )
             SELECT EXISTS(SELECT 1 FROM mobile_media_reset WHERE scope=?1 AND revision>?2)
                 OR EXISTS(SELECT 1 FROM ancestors a CROSS JOIN mobile_media_edits e
                           WHERE e.scope='' AND e.id=a.id AND e.revision>?2 AND e.present>?2+1)",
            params![query.folder_id, base],
            |row| row.get(0),
        )?;
        if scope_reset {
            return Ok(reset());
        }

        let mut select = db.prepare_cached(
            "SELECT e.id,e.present FROM mobile_media_edits e
             WHERE e.scope=?1 AND e.id>?2 AND e.revision>?3
               AND e.revision=(SELECT max(r.revision) FROM mobile_media_edits r
                               WHERE r.scope=e.scope AND r.id=e.id)
             ORDER BY e.id LIMIT ?4",
        )?;
        let mut lookup = db.prepare_cached(
            "SELECT id,parent,name,folder,size,created,modified,starred,thumbnail FROM items WHERE id=?1",
        )?;
        let mut rows = select.query(params![
            query.folder_id,
            after.as_deref().unwrap_or_default(),
            base,
            query.limit + 1,
        ])?;
        let mut last = None;
        let mut count = 0;
        let mut has_next = false;
        while let Some(row) = rows.next()? {
            if count == query.limit {
                has_next = true;
                break;
            }
            let id: String = row.get(0)?;
            if row.get::<_, bool>(1)? {
                let mut selected = lookup.query([&id])?;
                let row = selected
                    .next()?
                    .ok_or_else(|| anyhow::anyhow!("missing changed item"))?;
                result.entries.push(CachedEntry::from_row(row)?);
            } else {
                result.removed_ids.push(id.clone());
            }
            count += 1;
            last = Some(id);
        }
        if has_next { last } else { None }
    } else {
        result.entries = snapshot(db, &query.folder_id, after, query.limit + 1)?;
        if result.entries.len() > query.limit {
            result.entries.pop();
            result.entries.last().map(|row| row.entry.id.clone())
        } else {
            None
        }
    };
    result.next_after = next
        .map(|id| {
            serde_json::to_vec(&Cursor {
                scope: query.folder_id.clone(),
                revision: current,
                from: from.map(str::to_owned),
                id,
            })
            .map(|cursor| URL_SAFE_NO_PAD.encode(cursor))
        })
        .transpose()?;
    Ok(result)
}

struct Previous {
    id: String,
    parent: Option<String>,
    populated_folder: bool,
    visible_in: Vec<String>,
}

pub(super) struct Changes(Option<Vec<Previous>>);

impl Changes {
    // A full sync stages every visible item. Compare before replacing its
    // rows so a no-op reconciliation preserves the stable media revision.
    pub(super) fn capture(db: &Connection, full: bool) -> Result<Self> {
        if presentation_checkpoint(db)?.is_none() {
            return Ok(Self(None));
        }
        let mut changed = db.prepare(if full {
            "SELECT s.id,i.parent,i.folder=1 AND i.children>0,1 FROM staged s
             LEFT JOIN items i ON i.id=s.id WHERE i.id IS NULL OR
                 (i.parent,i.folder,i.name,i.size,i.modified,i.created,i.starred,i.thumbnail)
                 IS NOT (s.parent,s.folder,s.name,s.size,s.modified,s.created,s.starred,s.thumbnail)
             UNION ALL SELECT i.id,i.parent,i.folder=1 AND i.children>0,0 FROM items i
             WHERE i.id!='' AND i.parent IS NOT NULL AND
                 NOT EXISTS(SELECT 1 FROM staged s WHERE s.id=i.id)"
        } else {
            "SELECT s.id,i.parent,i.folder=1 AND i.children>0,s.folder IS NOT NULL FROM staged s
             LEFT JOIN items i ON i.id=s.id"
        })?;
        let rows = changed.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<bool>>(2)?.unwrap_or(false),
                row.get::<_, bool>(3)?,
            ))
        })?;
        let mut previous = Vec::new();
        for row in rows {
            let (id, parent, populated_folder, upsert) = row?;
            let visible_in = scopes(db, parent.clone())?;
            // Periodic reconciliation can garbage-collect old, detached
            // branches. They have already left every client projection.
            if !upsert && visible_in.is_empty() {
                continue;
            }
            if previous.len() == MAX_CHANGED {
                return Ok(Self(None));
            }
            previous.push(Previous {
                id,
                visible_in,
                parent,
                populated_folder,
            });
        }
        Ok(Self(Some(previous)))
    }

    pub(super) fn publish(self, db: &Connection) -> Result<()> {
        // Update the journal and the sync watermark in this same transaction.
        // The watermark's compatibility trigger applies only to legacy writers.
        db.execute(
            "UPDATE mobile_media_state SET managed=1 WHERE singleton=1",
            [],
        )?;
        let Some(previous) = self.0 else {
            db.execute_batch(
                "UPDATE mobile_media_state SET epoch=lower(hex(randomblob(16))), revision=0 WHERE singleton=1;
                 DELETE FROM mobile_media_edits;
                 DELETE FROM mobile_media_reset;",
            )?;
            return Ok(());
        };
        if previous.is_empty() {
            return Ok(());
        }
        let revision: i64 = db.query_row(
            "SELECT revision+1 FROM mobile_media_state WHERE singleton=1",
            [],
            |row| row.get(0),
        )?;
        let mut lookup = db.prepare_cached("SELECT parent,folder FROM items WHERE id=?1")?;
        let mut record = db.prepare_cached("INSERT INTO mobile_media_edits VALUES(?1,?2,?3,?4)")?;
        let mut reset = db.prepare_cached(
            "INSERT INTO mobile_media_reset VALUES(?1,?2)
             ON CONFLICT(scope) DO UPDATE SET revision=excluded.revision",
        )?;
        let mut previous_attachment = db.prepare_cached(
            "SELECT max(present) FROM mobile_media_edits
             WHERE scope='' AND id=?1 AND revision<?2 AND revision>?3 AND present>?3+1",
        )?;
        let oldest_revision = (revision - RETAIN_REVISIONS).max(0);
        let mut changed = false;
        for old in previous {
            let (parent, is_folder): (Option<String>, bool) = lookup
                .query_row([&old.id], |row| Ok((row.get(0)?, row.get(1)?)))
                .optional()?
                .unwrap_or_default();
            let visible_in = scopes(db, parent.clone())?;
            let moved_branch = old.populated_folder && old.parent != parent;
            let mut root_presence = PRESENT;
            if is_folder && !visible_in.is_empty() {
                if old.visible_in.is_empty() {
                    root_presence = revision + 1;
                } else if old.parent != parent {
                    // A client may skip both a scope's restoration and this
                    // move. Preserve the old reset boundary on the moved
                    // branch when it leaves the restored ancestor.
                    for scope in old.visible_in.iter().filter(|id| !visible_in.contains(id)) {
                        let attachment: Option<i64> = previous_attachment
                            .query_row(params![scope, revision, oldest_revision], |row| {
                                row.get(0)
                            })?;
                        root_presence = root_presence.max(attachment.unwrap_or(PRESENT));
                    }
                }
            }
            for scope in &old.visible_in {
                if !visible_in.contains(scope) {
                    record.execute(params![scope, old.id, revision, false])?;
                    if moved_branch {
                        reset.execute(params![scope, revision])?;
                    }
                    changed = true;
                }
            }
            for scope in &visible_in {
                let present = if scope.is_empty() {
                    root_presence
                } else {
                    PRESENT
                };
                record.execute(params![scope, old.id, revision, present])?;
                if moved_branch && !old.visible_in.contains(scope) {
                    reset.execute(params![scope, revision])?;
                }
                changed = true;
            }
        }
        if changed {
            db.execute(
                "UPDATE mobile_media_state SET revision=?1 WHERE singleton=1",
                [revision],
            )?;
            for sql in [
                "DELETE FROM mobile_media_edits WHERE revision<=?1",
                "DELETE FROM mobile_media_reset WHERE revision<=?1",
            ] {
                db.execute(sql, [revision - RETAIN_REVISIONS])?;
            }
        }
        Ok(())
    }
}

pub(super) fn finish(db: &Connection) -> Result<()> {
    db.execute(
        "UPDATE mobile_media_state SET managed=0 WHERE singleton=1",
        [],
    )?;
    Ok(())
}
