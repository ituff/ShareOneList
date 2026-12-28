// Drive catalog storage: SQLite schema, migrations, drive registry, and
// node upserts with an FTS5 (trigram) index kept in sync via triggers.
// The catalog is derived data — corruption is recovered by recreating the
// file; nothing here is a source of truth for the user's cloud.

use std::path::PathBuf;

use rusqlite::{params, Connection};

use crate::auth::cloud_config::CloudEnvironment;
use crate::errors::AppError;

const SCHEMA_VERSION: i64 = 1;

/// Registry entry for one indexed drive.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogDrive {
    pub account_id: String,
    pub cloud_env: String,
    pub drive_id: String,
    pub kind: String,
    pub name: String,
    pub site_name: String,
    pub status: String,
    pub node_count: i64,
    pub last_used_at: i64,
}

/// A catalog node as returned to the frontend (tree view / query results).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogNode {
    pub item_id: String,
    pub path: String,
    pub name: String,
    pub kind: String,
    pub desc: String,
    pub visit_count: i64,
    pub last_visited: i64,
}

/// A node to write into the catalog. `desc` is optional one-line context.
#[derive(Debug, Clone)]
pub struct CatalogNodeInput {
    pub path: String,
    pub item_id: String,
    pub name: String,
    pub kind: String, // 'folder' | 'file'
    pub desc: String,
}

/// SQLite-backed drive catalog.
pub struct CatalogStore {
    db_path: PathBuf,
}

pub fn env_str(env: &CloudEnvironment) -> &'static str {
    match env {
        CloudEnvironment::Global => "global",
        CloudEnvironment::China => "china",
    }
}

/// Portable snapshot of the catalog registry: drive rows and directory node
/// rows as JSON objects keyed by camelCase column names. Rows are stored
/// schema-tolerantly so a newer schema's extra columns are simply dropped.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CatalogSnapshot {
    pub drives: Vec<serde_json::Value>,
    pub nodes: Vec<serde_json::Value>,
}

impl CatalogStore {
    pub fn new(base_path: PathBuf) -> Self {
        Self {
            db_path: base_path.join("catalog.db"),
        }
    }

    pub fn open(&self) -> Result<Connection, AppError> {
        let conn = Connection::open(&self.db_path).map_err(|e| AppError::Config {
            message: format!("cannot open catalog database: {}", e),
        })?;
        Self::migrate(&conn)?;
        Ok(conn)
    }

    /// Forward-only migrations keyed by `PRAGMA user_version`.
    fn migrate(conn: &Connection) -> Result<(), AppError> {
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })?;
        if version >= SCHEMA_VERSION {
            return Ok(());
        }
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE IF NOT EXISTS drives (
                 account_id  TEXT NOT NULL,
                 cloud_env   TEXT NOT NULL,
                 drive_id    TEXT NOT NULL,
                 kind        TEXT NOT NULL,
                 name        TEXT NOT NULL,
                 site_name   TEXT NOT NULL DEFAULT '',
                 status      TEXT NOT NULL DEFAULT 'queued',
                 node_count  INTEGER NOT NULL DEFAULT 0,
                 last_used_at INTEGER NOT NULL DEFAULT 0,
                 PRIMARY KEY (account_id, drive_id)
             );
             CREATE TABLE IF NOT EXISTS nodes (
                 account_id  TEXT NOT NULL,
                 drive_id    TEXT NOT NULL,
                 item_id     TEXT NOT NULL DEFAULT '',
                 path        TEXT NOT NULL,
                 name        TEXT NOT NULL,
                 kind        TEXT NOT NULL,
                 desc        TEXT NOT NULL DEFAULT '',
                 parent_path TEXT NOT NULL DEFAULT '',
                 last_visited INTEGER NOT NULL DEFAULT 0,
                 visit_count INTEGER NOT NULL DEFAULT 0,
                 PRIMARY KEY (account_id, drive_id, path)
             );
             CREATE INDEX IF NOT EXISTS idx_nodes_parent
                 ON nodes(account_id, drive_id, parent_path);
             CREATE VIRTUAL TABLE node_fts USING fts5(
                 name, path, desc, tokenize='trigram'
             );
             CREATE TRIGGER nodes_ai AFTER INSERT ON nodes BEGIN
                 INSERT INTO node_fts(rowid, name, path, desc)
                     VALUES (new.rowid, new.name, new.path, new.desc);
             END;
             CREATE TRIGGER nodes_ad AFTER DELETE ON nodes BEGIN
                 DELETE FROM node_fts WHERE rowid = old.rowid;
             END;
             CREATE TRIGGER nodes_au AFTER UPDATE OF name, path, desc ON nodes BEGIN
                 DELETE FROM node_fts WHERE rowid = old.rowid;
                 INSERT INTO node_fts(rowid, name, path, desc)
                     VALUES (new.rowid, new.name, new.path, new.desc);
             END;
             CREATE TABLE IF NOT EXISTS usage (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 ts INTEGER NOT NULL,
                 account_id TEXT NOT NULL,
                 source TEXT NOT NULL,
                 question TEXT NOT NULL DEFAULT '',
                 payload TEXT NOT NULL DEFAULT '[]'
             );
             PRAGMA user_version = 1;
             COMMIT;",
        )
        .map_err(|e| AppError::Config {
            message: format!("catalog migration failed: {}", e),
        })
    }

    fn now() -> i64 {
        chrono::Utc::now().timestamp()
    }

    // ── Drive registry ──────────────────────────────────────────────────────

    /// Registers a drive (idempotent on (account, drive)); returns true when
    /// newly created — the caller uses this to decide whether to seed.
    pub fn register_drive(
        &self,
        account_id: &str,
        cloud_env: &CloudEnvironment,
        drive_id: &str,
        kind: &str,
        name: &str,
        site_name: &str,
    ) -> Result<bool, AppError> {
        let mut conn = self.open()?;
        let is_new: bool = {
            let check = conn
                .query_row(
                    "SELECT 1 FROM drives WHERE account_id = ?1 AND drive_id = ?2",
                    params![account_id, drive_id],
                    |_| Ok(()),
                )
                .is_ok();
            !check
        };
        let tx = conn.transaction().map_err(|e| AppError::Config {
            message: e.to_string(),
        })?;
        tx.execute(
            "INSERT INTO drives (account_id, cloud_env, drive_id, kind, name, site_name, status, last_used_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'queued', ?7)
             ON CONFLICT(account_id, drive_id) DO UPDATE SET
                 name = excluded.name,
                 site_name = CASE WHEN excluded.site_name != '' THEN excluded.site_name ELSE drives.site_name END,
                 kind = excluded.kind,
                 last_used_at = excluded.last_used_at",
            params![
                account_id,
                env_str(cloud_env),
                drive_id,
                kind,
                name,
                site_name,
                Self::now()
            ],
        )
        .map_err(|e| AppError::Config {
            message: e.to_string(),
        })?;
        tx.commit().map_err(|e| AppError::Config {
            message: e.to_string(),
        })?;
        Ok(is_new)
    }

    /// Registers a drive only when it does not exist yet (used by writebacks,
    /// which may fire before an explicit registration).
    pub fn register_drive_if_missing(
        &self,
        account_id: &str,
        cloud_env: &CloudEnvironment,
        drive_id: &str,
    ) -> Result<(), AppError> {
        if self.drive_status(account_id, drive_id)?.is_none() {
            self.register_drive(
                account_id,
                cloud_env,
                drive_id,
                "unknown",
                drive_id,
                "",
            )?;
        } else {
            let conn = self.open()?;
            conn.execute(
                "UPDATE drives SET last_used_at = ?3 WHERE account_id = ?1 AND drive_id = ?2",
                params![account_id, drive_id, Self::now()],
            )
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })?;
        }
        Ok(())
    }

    /// Deletes a drive and all its nodes. Unknown drives are fine.
    pub fn unregister_drive(&self, account_id: &str, drive_id: &str) -> Result<(), AppError> {
        let conn = self.open()?;
        conn.execute(
            "DELETE FROM nodes WHERE account_id = ?1 AND drive_id = ?2",
            params![account_id, drive_id],
        )
        .map_err(|e| AppError::Config {
            message: e.to_string(),
        })?;
        conn.execute(
            "DELETE FROM drives WHERE account_id = ?1 AND drive_id = ?2",
            params![account_id, drive_id],
        )
        .map_err(|e| AppError::Config {
            message: e.to_string(),
        })?;
        Ok(())
    }

    pub fn list_drives(&self) -> Result<Vec<CatalogDrive>, AppError> {
        let conn = self.open()?;
        let mut stmt = conn
            .prepare(
                "SELECT account_id, cloud_env, drive_id, kind, name, site_name, status, node_count, last_used_at
                 FROM drives ORDER BY last_used_at DESC",
            )
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })?;
        let rows = stmt
            .query_map([], |row| {
                Ok(CatalogDrive {
                    account_id: row.get(0)?,
                    cloud_env: row.get(1)?,
                    drive_id: row.get(2)?,
                    kind: row.get(3)?,
                    name: row.get(4)?,
                    site_name: row.get(5)?,
                    status: row.get(6)?,
                    node_count: row.get(7)?,
                    last_used_at: row.get(8)?,
                })
            })
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })
    }

    pub fn set_status(
        &self,
        account_id: &str,
        drive_id: &str,
        status: &str,
    ) -> Result<(), AppError> {
        let conn = self.open()?;
        conn.execute(
            "UPDATE drives SET status = ?3 WHERE account_id = ?1 AND drive_id = ?2",
            params![account_id, drive_id, status],
        )
        .map_err(|e| AppError::Config {
            message: e.to_string(),
        })?;
        Ok(())
    }

    pub fn drive_status(
        &self,
        account_id: &str,
        drive_id: &str,
    ) -> Result<Option<String>, AppError> {
        let conn = self.open()?;
        let status: Option<String> = conn
            .query_row(
                "SELECT status FROM drives WHERE account_id = ?1 AND drive_id = ?2",
                params![account_id, drive_id],
                |row| row.get(0),
            )
            .map(Some)
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                other => Err(AppError::Config {
                    message: other.to_string(),
                }),
            })?;
        Ok(status)
    }

    pub fn refresh_node_count(&self, account_id: &str, drive_id: &str) -> Result<i64, AppError> {
        let conn = self.open()?;
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM nodes WHERE account_id = ?1 AND drive_id = ?2",
                params![account_id, drive_id],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })?;
        conn.execute(
            "UPDATE drives SET node_count = ?3 WHERE account_id = ?1 AND drive_id = ?2",
            params![account_id, drive_id, count],
        )
        .map_err(|e| AppError::Config {
            message: e.to_string(),
        })?;
        Ok(count)
    }

    // ── Nodes ───────────────────────────────────────────────────────────────

    /// Upserts one node, adding `visit_delta` to its access counter and
    /// filling an empty `desc` from the input. Existing non-empty item_id,
    /// desc and accumulated visit_count survive the merge (Property 2/4).
    pub fn upsert_node(
        conn: &Connection,
        account_id: &str,
        drive_id: &str,
        node: &CatalogNodeInput,
        visit_delta: i64,
    ) -> Result<(), AppError> {
        let parent = match node.path.rfind('/') {
            Some(pos) => node.path[..pos].to_string(),
            None => String::new(),
        };
        conn.execute(
            "INSERT INTO nodes (account_id, drive_id, item_id, path, name, kind, desc, parent_path, last_visited, visit_count)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(account_id, drive_id, path) DO UPDATE SET
                 item_id = CASE WHEN excluded.item_id = '' THEN nodes.item_id ELSE excluded.item_id END,
                 name = excluded.name,
                 kind = excluded.kind,
                 parent_path = excluded.parent_path,
                 last_visited = CASE WHEN ?10 > 0 THEN ?9 ELSE nodes.last_visited END,
                 visit_count = nodes.visit_count + ?10,
                 desc = CASE WHEN nodes.desc = '' AND excluded.desc != '' THEN excluded.desc ELSE nodes.desc END",
            params![
                account_id,
                drive_id,
                node.item_id,
                node.path,
                node.name,
                node.kind,
                node.desc,
                parent,
                Self::now(),
                visit_delta
            ],
        )
        .map_err(|e| AppError::Config {
            message: e.to_string(),
        })?;
        Ok(())
    }

    /// Upserts a batch of nodes inside one transaction. On success refreshes
    /// the drive's node_count; on failure nothing is written.
    pub fn upsert_nodes(
        &self,
        account_id: &str,
        drive_id: &str,
        nodes: &[CatalogNodeInput],
        visit_delta: i64,
    ) -> Result<(), AppError> {
        let writes: Vec<(CatalogNodeInput, i64)> =
            nodes.iter().map(|n| (n.clone(), visit_delta)).collect();
        self.upsert_nodes_mixed(account_id, drive_id, &writes)
    }

    /// Batch upsert where each node carries its own visit delta (0 = sync
    /// metadata only, >0 = count visits). Single transaction.
    pub fn upsert_nodes_mixed(
        &self,
        account_id: &str,
        drive_id: &str,
        writes: &[(CatalogNodeInput, i64)],
    ) -> Result<(), AppError> {
        let mut conn = self.open()?;
        let tx = conn.transaction().map_err(|e| AppError::Config {
            message: e.to_string(),
        })?;
        for (node, delta) in writes {
            Self::upsert_node(&tx, account_id, drive_id, node, *delta)?;
        }
        tx.commit().map_err(|e| AppError::Config {
            message: e.to_string(),
        })?;
        self.refresh_node_count(account_id, drive_id)?;
        Ok(())
    }

    pub fn delete_drive_nodes(&self, account_id: &str, drive_id: &str) -> Result<(), AppError> {
        let conn = self.open()?;
        conn.execute(
            "DELETE FROM nodes WHERE account_id = ?1 AND drive_id = ?2",
            params![account_id, drive_id],
        )
        .map_err(|e| AppError::Config {
            message: e.to_string(),
        })?;
        self.refresh_node_count(account_id, drive_id)?;
        Ok(())
    }

    /// Direct children of `parent_path` ("" = drive root), account-scoped.
    pub fn children_of(
        &self,
        account_id: &str,
        drive_id: &str,
        parent_path: &str,
    ) -> Result<Vec<CatalogNode>, AppError> {
        let conn = self.open()?;
        let mut stmt = conn
            .prepare(
                "SELECT item_id, path, name, kind, desc, visit_count, last_visited
                 FROM nodes
                 WHERE account_id = ?1 AND drive_id = ?2 AND parent_path = ?3
                 ORDER BY kind DESC, name COLLATE NOCASE",
            )
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })?;
        let rows = stmt
            .query_map(params![account_id, drive_id, parent_path], |row| {
                Ok(CatalogNode {
                    item_id: row.get(0)?,
                    path: row.get(1)?,
                    name: row.get(2)?,
                    kind: row.get(3)?,
                    desc: row.get(4)?,
                    visit_count: row.get(5)?,
                    last_visited: row.get(6)?,
                })
            })
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })
    }

    // ── Backup snapshot ─────────────────────────────────────────────────────

    /// Export the drives registry and directory nodes (including each
    /// drive's stored node_count). The FTS index and usage ledger are
    /// intentionally excluded — FTS is maintained by triggers, usage is
    /// analytics. Restore refreshes node counts from the imported drives.
    pub fn export_all(&self) -> Result<CatalogSnapshot, AppError> {
        let conn = self.open()?;
        let mut drives = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT account_id, cloud_env, drive_id, kind, name, site_name, status,
                            node_count, last_used_at
                     FROM drives ORDER BY account_id, drive_id",
                )
                .map_err(|e| AppError::Config {
                    message: e.to_string(),
                })?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(serde_json::json!({
                        "accountId": row.get::<_, String>(0)?,
                        "cloudEnv": row.get::<_, String>(1)?,
                        "driveId": row.get::<_, String>(2)?,
                        "kind": row.get::<_, String>(3)?,
                        "name": row.get::<_, String>(4)?,
                        "siteName": row.get::<_, String>(5)?,
                        "status": row.get::<_, String>(6)?,
                        "nodeCount": row.get::<_, i64>(7)?,
                        "lastUsedAt": row.get::<_, i64>(8)?,
                    }))
                })
                .map_err(|e| AppError::Config {
                    message: e.to_string(),
                })?;
            for row in rows {
                drives.push(row.map_err(|e| AppError::Config {
                    message: e.to_string(),
                })?);
            }
        }

        let mut nodes = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT account_id, drive_id, item_id, path, name, kind, desc, parent_path,
                            last_visited, visit_count
                     FROM nodes ORDER BY account_id, drive_id, path",
                )
                .map_err(|e| AppError::Config {
                    message: e.to_string(),
                })?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(serde_json::json!({
                        "accountId": row.get::<_, String>(0)?,
                        "driveId": row.get::<_, String>(1)?,
                        "itemId": row.get::<_, String>(2)?,
                        "path": row.get::<_, String>(3)?,
                        "name": row.get::<_, String>(4)?,
                        "kind": row.get::<_, String>(5)?,
                        "desc": row.get::<_, String>(6)?,
                        "parentPath": row.get::<_, String>(7)?,
                        "lastVisited": row.get::<_, i64>(8)?,
                        "visitCount": row.get::<_, i64>(9)?,
                    }))
                })
                .map_err(|e| AppError::Config {
                    message: e.to_string(),
                })?;
            for row in rows {
                nodes.push(row.map_err(|e| AppError::Config {
                    message: e.to_string(),
                })?);
            }
        }

        Ok(CatalogSnapshot { drives, nodes })
    }

    /// Replace drives + nodes with the snapshot in a single transaction.
    /// FTS entries are maintained automatically by the insert triggers.
    pub fn import_all(&self, snapshot: &CatalogSnapshot) -> Result<(), AppError> {
        let mut conn = self.open()?;
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })?;
        let tx = conn.transaction().map_err(|e| AppError::Config {
            message: e.to_string(),
        })?;
        tx.execute("DELETE FROM nodes", [])
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })?;
        tx.execute("DELETE FROM drives", [])
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })?;

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO drives (account_id, cloud_env, drive_id, kind, name, site_name,
                                         status, node_count, last_used_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                )
                .map_err(|e| AppError::Config {
                    message: e.to_string(),
                })?;
            for d in &snapshot.drives {
                stmt.execute(params![
                    d["accountId"].as_str().unwrap_or_default(),
                    d["cloudEnv"].as_str().unwrap_or_default(),
                    d["driveId"].as_str().unwrap_or_default(),
                    d["kind"].as_str().unwrap_or_default(),
                    d["name"].as_str().unwrap_or_default(),
                    d["siteName"].as_str().unwrap_or_default(),
                    d["status"].as_str().unwrap_or("queued"),
                    d["nodeCount"].as_i64().unwrap_or(0),
                    d["lastUsedAt"].as_i64().unwrap_or(0),
                ])
                .map_err(|e| AppError::Config {
                    message: e.to_string(),
                })?;
            }
        }
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO nodes (account_id, drive_id, item_id, path, name, kind, desc,
                                        parent_path, last_visited, visit_count)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                )
                .map_err(|e| AppError::Config {
                    message: e.to_string(),
                })?;
            for n in &snapshot.nodes {
                stmt.execute(params![
                    n["accountId"].as_str().unwrap_or_default(),
                    n["driveId"].as_str().unwrap_or_default(),
                    n["itemId"].as_str().unwrap_or_default(),
                    n["path"].as_str().unwrap_or_default(),
                    n["name"].as_str().unwrap_or_default(),
                    n["kind"].as_str().unwrap_or_default(),
                    n["desc"].as_str().unwrap_or_default(),
                    n["parentPath"].as_str().unwrap_or_default(),
                    n["lastVisited"].as_i64().unwrap_or(0),
                    n["visitCount"].as_i64().unwrap_or(0),
                ])
                .map_err(|e| AppError::Config {
                    message: e.to_string(),
                })?;
            }
        }

        tx.commit().map_err(|e| AppError::Config {
            message: e.to_string(),
        })?;
        Ok(())
    }

    // ── Usage ledger ────────────────────────────────────────────────────────

    pub fn record_usage(
        &self,
        account_id: &str,
        source: &str,
        question: &str,
        payload: &serde_json::Value,
    ) -> Result<(), AppError> {
        let conn = self.open()?;
        conn.execute(
            "INSERT INTO usage (ts, account_id, source, question, payload) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                Self::now(),
                account_id,
                source,
                question,
                serde_json::to_string(payload).unwrap_or_default()
            ],
        )
        .map_err(|e| AppError::Config {
            message: e.to_string(),
        })?;
        Ok(())
    }
}

/// Per-source writeback counts over a recent window, for the sitemap page's
/// accumulation summary.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub browse: i64,
    pub search: i64,
    pub grounding: i64,
    pub grounding_read: i64,
    pub recent_questions: Vec<String>,
}

/// Aggregates the usage ledger for `account_id` (all accounts when None)
/// over the last `days` days.
pub fn usage_summary(
    store: &CatalogStore,
    account_id: Option<&str>,
    days: i64,
) -> Result<UsageSummary, AppError> {
    let conn = store.open()?;
    let since = chrono::Utc::now().timestamp() - days * 86_400;
    let mut summary = UsageSummary {
        browse: 0,
        search: 0,
        grounding: 0,
        grounding_read: 0,
        recent_questions: Vec::new(),
    };
    if let Some(account) = account_id {
        let mut stmt = conn
            .prepare(
                "SELECT source, COUNT(*) FROM usage
                 WHERE account_id = ?1 AND ts >= ?2 GROUP BY source",
            )
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })?;
        let rows = stmt
            .query_map(params![account, since], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })?;
        for (source, count) in rows.filter_map(|r| r.ok()) {
            match source.as_str() {
                "browse" => summary.browse = count,
                "search" => summary.search = count,
                "grounding" => summary.grounding = count,
                "grounding-read" => summary.grounding_read = count,
                _ => {}
            }
        }
        let mut stmt = conn
            .prepare(
                "SELECT question FROM usage
                 WHERE account_id = ?1 AND ts >= ?2 AND question != ''
                 ORDER BY ts DESC LIMIT 10",
            )
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })?;
        summary.recent_questions = stmt
            .query_map(params![account, since], |row| row.get(0))
            .map_err(|e| AppError::Config {
                message: e.to_string(),
            })?
            .filter_map(|r| r.ok())
            .collect();
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn make_store(dir: &TempDir) -> CatalogStore {
        CatalogStore::new(dir.path().to_path_buf())
    }

    fn node(path: &str, name: &str, kind: &str) -> CatalogNodeInput {
        CatalogNodeInput {
            path: path.into(),
            item_id: format!("id-{}", path),
            name: name.into(),
            kind: kind.into(),
            desc: String::new(),
        }
    }

    // Feature: drive-catalog, Property 1: registry unique per (account, drive)
    #[test]
    fn register_drive_is_idempotent_per_account_and_drive() {
        let dir = TempDir::new().unwrap();
        let store = make_store(&dir);

        assert!(store
            .register_drive("acc1", &CloudEnvironment::Global, "drv1", "onedrive", "OneDrive", "")
            .unwrap());
        assert!(!store
            .register_drive("acc1", &CloudEnvironment::Global, "drv1", "onedrive", "OneDrive 2", "")
            .unwrap());
        assert!(store
            .register_drive("acc2", &CloudEnvironment::China, "drv1", "onedrive", "CN", "")
            .unwrap());

        // list_drives sorts by last use, so either account can be first.
        let drives = store.list_drives().unwrap();
        assert_eq!(drives.len(), 2);
        for (account, expected_name) in [("acc1", "OneDrive 2"), ("acc2", "CN")] {
            let drive = drives
                .iter()
                .find(|d| d.account_id == account && d.drive_id == "drv1")
                .expect("each account must retain its own drive");
            assert_eq!(drive.name, expected_name, "wrong metadata for {account}");
        }
    }

    // Feature: drive-catalog, Property 2: node upsert idempotent, stats survive
    #[test]
    fn upsert_is_idempotent_and_preserves_stats() {
        let dir = TempDir::new().unwrap();
        let store = make_store(&dir);
        store
            .register_drive("acc1", &CloudEnvironment::Global, "drv1", "onedrive", "OD", "")
            .unwrap();

        let mut n = node("R&D/report.pdf", "report.pdf", "file");
        n.desc = "2025 report".into();
        store.upsert_nodes("acc1", "drv1", &[n.clone()], 1).unwrap();
        store.upsert_nodes("acc1", "drv1", &[n.clone()], 1).unwrap();

        let renamed = CatalogNodeInput {
            name: "report-final.pdf".into(),
            item_id: "id-R&D/report.pdf".into(),
            ..node("R&D/report.pdf", "report.pdf", "file")
        };
        store.upsert_nodes("acc1", "drv1", &[renamed], 0).unwrap();

        let conn = store.open().unwrap();
        let (count, visits, desc, item_id, name): (i64, i64, String, String, String) = conn
            .query_row(
                "SELECT COUNT(*), visit_count, desc, item_id, name FROM nodes
                 WHERE account_id='acc1' AND drive_id='drv1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(count, 1);
        assert_eq!(visits, 2, "visits only increment when delta > 0");
        assert_eq!(desc, "2025 report");
        assert_eq!(item_id, "id-R&D/report.pdf");
        assert_eq!(name, "report-final.pdf", "wire rename must refresh name");
    }

    // Feature: drive-catalog, Property 3: FTS stays in sync across DML
    #[test]
    fn fts_tracks_insert_update_delete() {
        let dir = TempDir::new().unwrap();
        let store = make_store(&dir);
        store
            .register_drive("acc1", &CloudEnvironment::Global, "drv1", "onedrive", "OD", "")
            .unwrap();

        store
            .upsert_nodes("acc1", "drv1", &[node("R&D/notes.md", "notes.md", "file")], 0)
            .unwrap();
        let conn = store.open().unwrap();
        let fts_rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM node_fts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fts_rows, 1);

        let renamed = CatalogNodeInput {
            name: "meeting-notes.md".into(),
            item_id: "id-R&D/notes.md".into(),
            ..node("R&D/notes.md", "notes.md", "file")
        };
        drop(conn);
        store.upsert_nodes("acc1", "drv1", &[renamed], 0).unwrap();
        let conn = store.open().unwrap();
        let fts_rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM node_fts", [], |r| r.get(0))
            .unwrap();
        let hit: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM node_fts WHERE node_fts MATCH '\"meeting-notes\"'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(fts_rows, 1);
        assert_eq!(hit, 1);

        drop(conn);
        store.delete_drive_nodes("acc1", "drv1").unwrap();
        let conn = store.open().unwrap();
        let fts_rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM node_fts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fts_rows, 0);
    }

    #[test]
    fn migrations_are_idempotent() {
        let dir = TempDir::new().unwrap();
        let store = make_store(&dir);
        store.open().unwrap();
        store.open().unwrap();
        assert!(store.list_drives().unwrap().is_empty());
    }

    #[test]
    fn catalog_snapshot_round_trip_restores_rows_and_fts() {
        let dir = TempDir::new().unwrap();
        let store = make_store(&dir);
        store
            .register_drive("acc1", &CloudEnvironment::Global, "drv1", "onedrive", "OD", "Site A")
            .unwrap();
        store
            .upsert_nodes(
                "acc1",
                "drv1",
                &[node("R&D/notes.md", "notes.md", "file"), node("R&D", "R&D", "folder")],
                2,
            )
            .unwrap();

        let snapshot = store.export_all().unwrap();
        assert_eq!(snapshot.drives.len(), 1);
        assert_eq!(snapshot.nodes.len(), 2);

        // Restore into a fresh location (simulates another machine).
        let target_dir = TempDir::new().unwrap();
        let target = make_store(&target_dir);
        target.import_all(&snapshot).unwrap();

        assert_eq!(target.list_drives().unwrap().len(), 1);
        let children = target
            .children_of("acc1", "drv1", "")
            .unwrap();
        assert_eq!(children.len(), 1, "only the folder is a root-level child");
        assert_eq!(children[0].name, "R&D");

        // FTS must be repopulated by the insert triggers so search keeps
        // working after restore.
        let conn = target.open().unwrap();
        let hits: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM node_fts WHERE node_fts MATCH '\"notes\"'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hits, 1);
        let node_count: i64 = conn
            .query_row(
                "SELECT node_count FROM drives WHERE account_id='acc1' AND drive_id='drv1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(node_count, 2, "drive node_count travels with the snapshot");
    }

    #[test]
    fn unregister_removes_nodes() {
        let dir = TempDir::new().unwrap();
        let store = make_store(&dir);
        store
            .register_drive("acc1", &CloudEnvironment::Global, "drv1", "onedrive", "OD", "")
            .unwrap();
        store
            .upsert_nodes("acc1", "drv1", &[node("a.txt", "a.txt", "file")], 0)
            .unwrap();
        store.unregister_drive("acc1", "drv1").unwrap();
        assert!(store.list_drives().unwrap().is_empty());
        let conn = store.open().unwrap();
        let nodes: i64 = conn
            .query_row("SELECT COUNT(*) FROM nodes", [], |r| r.get(0))
            .unwrap();
        assert_eq!(nodes, 0);
    }

    #[test]
    fn children_of_scopes_by_parent_and_account() {
        let dir = TempDir::new().unwrap();
        let store = make_store(&dir);
        store
            .register_drive("acc1", &CloudEnvironment::Global, "drv1", "onedrive", "OD", "")
            .unwrap();
        store
            .register_drive("acc2", &CloudEnvironment::Global, "drv1", "onedrive", "OD2", "")
            .unwrap();
        store
            .upsert_nodes(
                "acc1",
                "drv1",
                &[
                    node("R&D", "R&D", "folder"),
                    node("R&D/a.pdf", "a.pdf", "file"),
                    node("R&D/sub", "sub", "folder"),
                    node("Other", "Other", "folder"),
                    node("Other/b.pdf", "b.pdf", "file"),
                ],
                0,
            )
            .unwrap();
        store
            .upsert_nodes(
                "acc2",
                "drv1",
                &[node("R&D/other.txt", "other.txt", "file")],
                0,
            )
            .unwrap();

        let children = store.children_of("acc1", "drv1", "R&D").unwrap();
        assert_eq!(children.len(), 2, "direct children only");

        let root = store.children_of("acc1", "drv1", "").unwrap();
        assert_eq!(root.len(), 2, "R&D folder + Other folder at root");

        let acc2 = store.children_of("acc2", "drv1", "R&D").unwrap();
        assert_eq!(acc2.len(), 1);
        assert_eq!(acc2[0].name, "other.txt");
    }

    #[test]
    fn usage_summary_groups_by_source() {
        let dir = TempDir::new().unwrap();
        let store = make_store(&dir);
        store
            .register_drive("acc1", &CloudEnvironment::Global, "drv1", "onedrive", "OD", "")
            .unwrap();
        store
            .record_usage("acc1", "browse", "", &serde_json::json!({}))
            .unwrap();
        store
            .record_usage("acc1", "browse", "", &serde_json::json!({}))
            .unwrap();
        store
            .record_usage("acc1", "grounding", "TLOB 成本", &serde_json::json!({}))
            .unwrap();

        let summary = usage_summary(&store, Some("acc1"), 7).unwrap();
        assert_eq!(summary.browse, 2);
        assert_eq!(summary.grounding, 1);
        assert_eq!(summary.recent_questions, vec!["TLOB 成本".to_string()]);

        assert_eq!(usage_summary(&store, Some("acc9"), 7).unwrap().browse, 0);
    }
}
