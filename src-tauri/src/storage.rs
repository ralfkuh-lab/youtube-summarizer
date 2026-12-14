use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use sync_proto::now_canonical;

use crate::models::{
    Chapter, Chat, ChatContextOptions, ChatMessageRecord, Collection, NewChatMessage, NewVideo,
    Summary, Video,
};
use crate::sync::{self, Checkpoints};

pub type AppResult<T> = Result<T, String>;

pub const VIDEO_EXISTS_ERROR: &str = "Video bereits in der Liste vorhanden";

const VIDEO_COLUMNS: &str = r#"
    id, video_id, url, title, thumbnail_url, thumbnail_data,
    transcript, chapters, summary, summary_provider, summary_model,
    published_at, description, created_at, updated_at, transcript_error,
    (transcript IS NOT NULL AND transcript != '') AS has_transcript,
    (summary IS NOT NULL AND summary != '') AS has_summary,
    local_only
"#;

const VIDEO_LIST_COLUMNS: &str = r#"
    id, video_id, url, title, thumbnail_url, thumbnail_data,
    NULL AS transcript, NULL AS chapters, NULL AS summary, summary_provider, summary_model,
    published_at, NULL AS description, created_at, updated_at, transcript_error,
    (transcript IS NOT NULL AND transcript != '') AS has_transcript,
    (summary IS NOT NULL AND summary != '') AS has_summary,
    local_only
"#;

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub db_path: PathBuf,
    pub config_path: PathBuf,
}

pub(crate) fn open_db(paths: &AppPaths) -> AppResult<Connection> {
    let conn = Connection::open(&paths.db_path)
        .map_err(|err| format!("Datenbank konnte nicht geöffnet werden: {err}"))?;
    conn.execute_batch("PRAGMA foreign_keys = ON;")
        .and_then(|_| conn.busy_timeout(Duration::from_millis(5000)))
        .map_err(|err| format!("Datenbank konnte nicht konfiguriert werden: {err}"))?;
    Ok(conn)
}

/// Spalten von `videos` (ohne die Sync-Spalten am Ende); der Tabellenumbau
/// kopiert davon, was die alte Tabelle hat.
const VIDEOS_TABLE: &str = r#"
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    video_id TEXT NOT NULL,
    url TEXT NOT NULL,
    title TEXT NOT NULL,
    thumbnail_url TEXT NOT NULL,
    thumbnail_data BLOB,
    transcript TEXT,
    chapters TEXT,
    summary TEXT,
    summary_provider TEXT,
    summary_model TEXT,
    published_at TEXT,
    description TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    transcript_error TEXT,
    uid TEXT,
    local_only INTEGER NOT NULL DEFAULT 0,
    published INTEGER NOT NULL DEFAULT 0
"#;

const BASE_SCHEMA: &str = r#"
    CREATE TABLE IF NOT EXISTS collections (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL UNIQUE,
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL,
        uid TEXT
    );

    CREATE UNIQUE INDEX IF NOT EXISTS idx_collections_name_nocase
        ON collections(name COLLATE NOCASE);

    CREATE TABLE IF NOT EXISTS video_collections (
        video_id INTEGER NOT NULL,
        collection_id INTEGER NOT NULL,
        created_at TEXT NOT NULL,
        PRIMARY KEY (video_id, collection_id),
        FOREIGN KEY (video_id) REFERENCES videos(id) ON DELETE CASCADE,
        FOREIGN KEY (collection_id) REFERENCES collections(id) ON DELETE CASCADE
    );

    CREATE INDEX IF NOT EXISTS idx_video_collections_video_id
        ON video_collections(video_id);
    CREATE INDEX IF NOT EXISTS idx_video_collections_collection_id
        ON video_collections(collection_id);

    CREATE TABLE IF NOT EXISTS summaries (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        video_id INTEGER NOT NULL,
        created_at TEXT NOT NULL,
        summary TEXT NOT NULL,
        provider TEXT,
        model TEXT,
        options TEXT,
        uid TEXT,
        FOREIGN KEY (video_id) REFERENCES videos(id) ON DELETE CASCADE
    );
    CREATE INDEX IF NOT EXISTS idx_summaries_video_id ON summaries(video_id);

    CREATE TABLE IF NOT EXISTS chats (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        video_id INTEGER NOT NULL,
        title TEXT NOT NULL,
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL,
        context_options TEXT,
        uid TEXT,
        FOREIGN KEY (video_id) REFERENCES videos(id) ON DELETE CASCADE
    );

    CREATE TABLE IF NOT EXISTS chat_messages (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        chat_id INTEGER NOT NULL,
        role TEXT NOT NULL,
        content TEXT NOT NULL,
        tool_calls TEXT,
        tool_call_id TEXT,
        provider TEXT,
        model TEXT,
        created_at TEXT NOT NULL,
        round_uid TEXT,
        position INTEGER,
        FOREIGN KEY (chat_id) REFERENCES chats(id) ON DELETE CASCADE
    );

    CREATE INDEX IF NOT EXISTS idx_chat_messages_chat ON chat_messages(chat_id, id);
    CREATE INDEX IF NOT EXISTS idx_chats_video ON chats(video_id, updated_at);
"#;

/// Erst nach dem Umbau von `videos` anlegbar (Altbestand hat keine uid).
const SYNC_INDEXES: &str = r#"
    CREATE UNIQUE INDEX IF NOT EXISTS idx_videos_uid ON videos(uid);
    CREATE INDEX IF NOT EXISTS idx_videos_video_id ON videos(video_id);
    CREATE UNIQUE INDEX IF NOT EXISTS idx_summaries_uid ON summaries(uid);
    CREATE UNIQUE INDEX IF NOT EXISTS idx_chats_uid ON chats(uid);
    CREATE UNIQUE INDEX IF NOT EXISTS idx_collections_uid ON collections(uid);
    CREATE INDEX IF NOT EXISTS idx_chat_messages_round ON chat_messages(round_uid, id);
"#;

/// Zeitstempelspalten, die lokal kanonisch sind. `videos.published_at` kommt
/// frei formatiert von YouTube und bleibt, wie es ist.
const TIMESTAMP_COLUMNS: [(&str, &str); 9] = [
    ("videos", "created_at"),
    ("videos", "updated_at"),
    ("summaries", "created_at"),
    ("chats", "created_at"),
    ("chats", "updated_at"),
    ("chat_messages", "created_at"),
    ("collections", "created_at"),
    ("collections", "updated_at"),
    ("video_collections", "created_at"),
];

pub fn init_db(paths: &AppPaths) -> AppResult<()> {
    let mut conn = open_db(paths)?;
    migrate(&mut conn, None)
}

/// Migration nach docs/spec-sync.md („Migration“), idempotent in einer
/// `IMMEDIATE`-Transaktion. `abort_after` bricht in Tests nach dem n-ten
/// Zwischenstand ab (Referenzfälle C19, C21).
pub(crate) fn migrate(conn: &mut Connection, abort_after: Option<usize>) -> AppResult<()> {
    let migration_error =
        |err: rusqlite::Error| format!("Datenbank konnte nicht migriert werden: {err}");
    conn.query_row("PRAGMA journal_mode = WAL", [], |row| {
        row.get::<_, String>(0)
    })
    .map_err(migration_error)?;
    // SQLite-Verfahren für den Tabellenumbau: Fremdschlüssel vor BEGIN aus,
    // nach dem Commit wieder an.
    conn.execute_batch("PRAGMA foreign_keys = OFF;")
        .map_err(migration_error)?;
    let result = migrate_in_transaction(conn, &mut Checkpoints::new(abort_after));
    let restored = conn
        .execute_batch("PRAGMA foreign_keys = ON;")
        .map_err(migration_error);
    result.and(restored)
}

fn migrate_in_transaction(conn: &mut Connection, steps: &mut Checkpoints) -> AppResult<()> {
    let migration_error =
        |err: rusqlite::Error| format!("Datenbank konnte nicht migriert werden: {err}");
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(migration_error)?;
    tx.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS videos ({VIDEOS_TABLE});\n{BASE_SCHEMA}"
    ))
    .map_err(|err| format!("Datenbank konnte nicht initialisiert werden: {err}"))?;
    steps.pass()?;
    ensure_video_column(&tx, "description", "TEXT")?;
    ensure_video_column(&tx, "transcript_error", "TEXT")?;
    // Etappe 3: Kontext-Wahl je Chat (NULL = Standard).
    ensure_table_column(&tx, "chats", "context_options", "TEXT")?;
    ensure_table_column(&tx, "summaries", "uid", "TEXT")?;
    ensure_table_column(&tx, "chats", "uid", "TEXT")?;
    ensure_table_column(&tx, "collections", "uid", "TEXT")?;
    ensure_table_column(&tx, "chat_messages", "round_uid", "TEXT")?;
    ensure_table_column(&tx, "chat_messages", "position", "INTEGER")?;
    steps.pass()?;
    // Altlasten blockieren den Start nicht: nur neue Verletzungen brechen ab.
    let orphans = foreign_key_violations(&tx)?;
    if !orphans.is_empty() {
        eprintln!(
            "Migration: {} verwaiste Zeilen (Fremdschlüssel) bleiben unverändert und werden nicht synchronisiert",
            orphans.len()
        );
    }
    rebuild_videos(&tx, steps)?;
    steps.pass()?;
    tx.execute_batch(SYNC_INDEXES).map_err(migration_error)?;
    steps.pass()?;
    assign_uids(&tx)?;
    steps.pass()?;
    group_rounds(&tx)?;
    steps.pass()?;
    canonicalize_timestamps(&tx)?;
    steps.pass()?;
    sync::schema::install(&tx)?;
    steps.pass()?;
    backfill_legacy_summaries(&tx)?;
    steps.pass()?;
    sync::outbox::seed_once(&tx)?;
    steps.pass()?;
    let introduced = foreign_key_violations(&tx)?.difference(&orphans).count();
    if introduced > 0 {
        return Err(format!(
            "Datenbank konnte nicht migriert werden: {introduced} neue Fremdschlüssel-Verletzungen"
        ));
    }
    tx.commit().map_err(migration_error)
}

/// `(Tabelle, rowid, Elterntabelle, Schlüsselnummer)` je Verletzung.
fn foreign_key_violations(conn: &Connection) -> AppResult<BTreeSet<(String, i64, String, i64)>> {
    let check_error =
        |err: rusqlite::Error| format!("Fremdschlüssel konnten nicht geprüft werden: {err}");
    let mut stmt = conn
        .prepare(r#"SELECT "table", rowid, parent, fkid FROM pragma_foreign_key_check"#)
        .map_err(check_error)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .map_err(check_error)?;
    rows.collect::<Result<_, _>>().map_err(check_error)
}

fn table_columns(conn: &Connection, table: &str) -> AppResult<Vec<String>> {
    let mut stmt = conn
        .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
        .map_err(|err| format!("Tabelle {table} konnte nicht geprüft werden: {err}"))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|err| format!("Tabelle {table} konnte nicht geprüft werden: {err}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("Tabelle {table} konnte nicht geprüft werden: {err}"))
}

/// Baut eine Alt-`videos` (mit `UNIQUE(video_id)`, ohne Sync-Spalten) nach dem
/// SQLite-Verfahren um: neue Tabelle, Daten mit Integer-ids kopieren, alte
/// löschen, neue umbenennen, Autoincrement-Stand übernehmen. Nie die alte
/// Tabelle zuerst umbenennen (die Fremdschlüssel der Kinder zögen mit).
fn rebuild_videos(conn: &Connection, steps: &mut Checkpoints) -> AppResult<()> {
    let rebuild_error =
        |err: rusqlite::Error| format!("Tabelle videos konnte nicht umgebaut werden: {err}");
    let old_columns = table_columns(conn, "videos")?;
    if old_columns.iter().any(|name| name == "uid") {
        return Ok(());
    }
    let sequence: Option<i64> = conn
        .query_row(
            "SELECT seq FROM sqlite_sequence WHERE name = 'videos'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(rebuild_error)?;
    conn.execute_batch(&format!("CREATE TABLE videos_new ({VIDEOS_TABLE});"))
        .map_err(rebuild_error)?;
    let new_columns = table_columns(conn, "videos_new")?;
    let copied = old_columns
        .iter()
        .filter(|name| new_columns.contains(name))
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    conn.execute(
        &format!("INSERT INTO videos_new ({copied}) SELECT {copied} FROM videos"),
        [],
    )
    .map_err(rebuild_error)?;
    steps.pass()?;
    conn.execute_batch("DROP TABLE videos;")
        .map_err(rebuild_error)?;
    steps.pass()?;
    conn.execute_batch("ALTER TABLE videos_new RENAME TO videos;")
        .map_err(rebuild_error)?;
    steps.pass()?;
    if let Some(sequence) = sequence {
        conn.execute("DELETE FROM sqlite_sequence WHERE name = 'videos'", [])
            .and_then(|_| {
                conn.execute(
                    "INSERT INTO sqlite_sequence (name, seq) VALUES ('videos', ?1)",
                    params![sequence],
                )
            })
            .map_err(rebuild_error)?;
    }
    Ok(())
}

/// Vergibt fehlende uids. Summaries bekommen sie aufsteigend in id-Reihenfolge,
/// damit `created_at DESC, uid DESC` bei gleichen Zeitstempeln wie bisher
/// (`id DESC`) sortiert.
fn assign_uids(conn: &Connection) -> AppResult<()> {
    let uid_error = |err: rusqlite::Error| format!("uids konnten nicht vergeben werden: {err}");
    for table in ["videos", "chats", "collections"] {
        conn.execute(
            &format!("UPDATE {table} SET uid = lower(hex(randomblob(16))) WHERE uid IS NULL"),
            [],
        )
        .map_err(uid_error)?;
    }
    let ids = {
        let mut stmt = conn
            .prepare("SELECT id FROM summaries WHERE uid IS NULL ORDER BY id")
            .map_err(uid_error)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, i64>(0))
            .map_err(uid_error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(uid_error)?
    };
    let uids = sync::new_uids(conn, ids.len())?;
    for (id, uid) in ids.into_iter().zip(uids) {
        conn.execute(
            "UPDATE summaries SET uid = ?1 WHERE id = ?2",
            params![uid, id],
        )
        .map_err(uid_error)?;
    }
    Ok(())
}

/// Eine Runde je `(chat_id, created_at)` mit den ursprünglichen Zeitstempeln
/// (vor dem Kanonisieren), `position` nach `id`. Die uids steigen in
/// id-Reihenfolge, damit `created_at, round_uid, position` die bisherige
/// Reihenfolge nach `id` erhält.
fn group_rounds(conn: &Connection) -> AppResult<()> {
    let round_error =
        |err: rusqlite::Error| format!("Chat-Runden konnten nicht gebildet werden: {err}");
    let groups = {
        let mut stmt = conn
            .prepare(
                "SELECT chat_id, created_at FROM chat_messages WHERE round_uid IS NULL \
                 GROUP BY chat_id, created_at ORDER BY MIN(id)",
            )
            .map_err(round_error)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(round_error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(round_error)?
    };
    let uids = sync::new_uids(conn, groups.len())?;
    for ((chat_id, created_at), uid) in groups.into_iter().zip(uids) {
        conn.execute(
            "UPDATE chat_messages SET round_uid = ?1 \
             WHERE chat_id = ?2 AND created_at = ?3 AND round_uid IS NULL",
            params![uid, chat_id, created_at],
        )
        .map_err(round_error)?;
    }
    conn.execute(
        "UPDATE chat_messages SET position = ( \
             SELECT COUNT(*) FROM chat_messages m \
             WHERE m.round_uid = chat_messages.round_uid AND m.id < chat_messages.id) \
         WHERE position IS NULL",
        [],
    )
    .map_err(round_error)?;
    Ok(())
}

/// Kanonisiert alle lokalen Zeitstempel. Nicht lesbare Werte bleiben stehen,
/// statt zu NULL zu werden.
fn canonicalize_timestamps(conn: &Connection) -> AppResult<()> {
    let format = sync::CANONICAL_TIME_FORMAT;
    for (table, column) in TIMESTAMP_COLUMNS {
        let canonical = format!("strftime('{format}', {column})");
        conn.execute(
            &format!(
                "UPDATE {table} SET {column} = {canonical} \
                 WHERE {canonical} IS NOT NULL AND {canonical} != {column}"
            ),
            [],
        )
        .map_err(|err| format!("Zeitstempel konnten nicht vereinheitlicht werden: {err}"))?;
    }
    Ok(())
}

/// Adds a column to an existing videos table; CREATE TABLE IF NOT EXISTS
/// only covers fresh databases.
fn ensure_video_column(conn: &Connection, name: &str, column_type: &str) -> AppResult<()> {
    ensure_table_column(conn, "videos", name, column_type)
}

/// Ergaenzt eine Spalte in einer bestehenden Tabelle (nachgeruestete Spalten).
fn ensure_table_column(
    conn: &Connection,
    table: &str,
    name: &str,
    column_type: &str,
) -> AppResult<()> {
    let exists = conn
        .prepare(&format!(
            "SELECT 1 FROM pragma_table_info('{table}') WHERE name = ?1"
        ))
        .and_then(|mut stmt| stmt.exists(params![name]))
        .map_err(|err| format!("Tabelle {table} konnte nicht geprüft werden: {err}"))?;
    if !exists {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {name} {column_type}"),
            [],
        )
        .map_err(|err| format!("Spalte {name} konnte nicht ergänzt werden: {err}"))?;
    }
    Ok(())
}

fn backfill_legacy_summaries(conn: &Connection) -> AppResult<()> {
    conn.execute(
        r#"
        INSERT INTO summaries (uid, video_id, created_at, summary, provider, model, options)
        SELECT
            lower(hex(randomblob(16))),
            v.id,
            COALESCE(NULLIF(v.updated_at, ''), v.created_at),
            v.summary,
            v.summary_provider,
            v.summary_model,
            NULL
        FROM videos v
        WHERE v.summary IS NOT NULL
          AND TRIM(v.summary) != ''
          AND NOT EXISTS (SELECT 1 FROM summaries s WHERE s.video_id = v.id)
        "#,
        [],
    )
    .map_err(|err| format!("Zusammenfassungshistorie konnte nicht nachgezogen werden: {err}"))?;
    Ok(())
}

pub fn video_exists(paths: &AppPaths, video_id: &str) -> AppResult<bool> {
    let conn = open_db(paths)?;
    let exists = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM videos WHERE video_id = ?1)",
            params![video_id],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|err| format!("Video konnte nicht geprüft werden: {err}"))?;
    Ok(exists == 1)
}

/// Legt ein Video an. Die Dublettenprüfung läuft im selben Statement wie das
/// Einfügen, damit zwei gleichzeitige Aufrufe nicht beide einfügen.
/// `local_only` entspricht der Einstellung `newVideosLocal`.
pub fn insert_video(paths: &AppPaths, video: NewVideo, local_only: bool) -> AppResult<Video> {
    let conn = open_db(paths)?;
    let now = now_canonical();
    let transcript_error = if video.transcript.is_some() {
        None
    } else {
        video.transcript_error
    };
    let inserted = conn
        .execute(
            r#"
        INSERT INTO videos (
            uid, video_id, url, title, thumbnail_url, thumbnail_data,
            transcript, chapters, summary, created_at, updated_at, published_at, description,
            transcript_error, local_only
        )
        SELECT lower(hex(randomblob(16))), ?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?8, ?9, ?10, ?11, ?12
        WHERE NOT EXISTS (SELECT 1 FROM videos WHERE video_id = ?1)
        "#,
            params![
                video.video_id,
                video.url,
                video.title,
                video.thumbnail_url,
                video.thumbnail_data,
                video.transcript,
                video.chapters,
                now,
                video.published_at,
                video.description,
                transcript_error,
                local_only,
            ],
        )
        .map_err(|err| format!("Video konnte nicht gespeichert werden: {err}"))?;
    if inserted == 0 {
        return Err(VIDEO_EXISTS_ERROR.to_string());
    }

    get_video(paths, conn.last_insert_rowid())?
        .ok_or_else(|| "Gespeichertes Video wurde nicht gefunden".to_string())
}

pub fn get_videos(paths: &AppPaths) -> AppResult<Vec<Video>> {
    let conn = open_db(paths)?;
    let mut stmt = conn
        .prepare(&format!(
            r#"
            SELECT {VIDEO_LIST_COLUMNS}
            FROM videos
            ORDER BY created_at DESC
            "#
        ))
        .map_err(|err| format!("Videos konnten nicht geladen werden: {err}"))?;

    let rows = stmt
        .query_map([], row_to_video)
        .map_err(|err| format!("Videos konnten nicht gelesen werden: {err}"))?;

    let mut videos = rows
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("Video konnte nicht gelesen werden: {err}"))?;
    hydrate_video_collections(&conn, &mut videos)?;
    Ok(videos)
}

pub fn get_video(paths: &AppPaths, id: i64) -> AppResult<Option<Video>> {
    let conn = open_db(paths)?;
    let mut video = conn
        .query_row(
            &format!("SELECT {VIDEO_COLUMNS} FROM videos WHERE id = ?1"),
            params![id],
            row_to_video,
        )
        .optional()
        .map_err(|err| format!("Video konnte nicht geladen werden: {err}"))?;
    if let Some(video) = video.as_mut() {
        video.collection_ids = get_video_collection_ids(&conn, id)?;
    }
    Ok(video)
}

pub fn delete_video(paths: &AppPaths, id: i64) -> AppResult<()> {
    let conn = open_db(paths)?;
    conn.execute("DELETE FROM videos WHERE id = ?1", params![id])
        .map_err(|err| format!("Video konnte nicht gelöscht werden: {err}"))?;
    Ok(())
}

pub fn update_summary(
    paths: &AppPaths,
    id: i64,
    summary: &str,
    provider: Option<&str>,
    model: Option<&str>,
    options: Option<&str>,
) -> AppResult<Video> {
    let mut conn = open_db(paths)?;
    let now = now_canonical();
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| format!("Zusammenfassung konnte nicht gespeichert werden: {err}"))?;
    let exists = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM videos WHERE id = ?1)",
            params![id],
            |row| row.get::<_, bool>(0),
        )
        .map_err(|err| format!("Zusammenfassung konnte nicht gespeichert werden: {err}"))?;
    if !exists {
        return Err("Video nicht gefunden".to_string());
    }
    tx.execute(
        "INSERT INTO summaries (uid, video_id, created_at, summary, provider, model, options) \
         VALUES (lower(hex(randomblob(16))), ?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, now, summary, provider, model, options],
    )
    .map_err(|err| format!("Zusammenfassungshistorie konnte nicht gespeichert werden: {err}"))?;
    refresh_latest_summary(&tx, id, &now)?;
    tx.commit()
        .map_err(|err| format!("Zusammenfassung konnte nicht gespeichert werden: {err}"))?;
    get_video(paths, id)?.ok_or_else(|| "Video nicht gefunden".to_string())
}

/// Setzt `videos.summary*` auf die neueste Zusammenfassung (`created_at DESC,
/// uid DESC`, global stabil) oder leert sie.
pub(crate) fn refresh_latest_summary(conn: &Connection, video_id: i64, now: &str) -> AppResult<()> {
    let newest = conn
        .query_row(
            r#"
            SELECT summary, provider, model
            FROM summaries
            WHERE video_id = ?1
            ORDER BY created_at DESC, uid DESC
            LIMIT 1
            "#,
            params![video_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            },
        )
        .optional()
        .map_err(|err| format!("Zusammenfassung konnte nicht aktualisiert werden: {err}"))?;
    let (summary, provider, model) = match newest {
        Some((summary, provider, model)) => (Some(summary), provider, model),
        None => (None, None, None),
    };
    conn.execute(
        "UPDATE videos SET summary = ?1, summary_provider = ?2, summary_model = ?3, updated_at = ?4 WHERE id = ?5",
        params![summary, provider, model, now, video_id],
    )
    .map_err(|err| format!("Zusammenfassung konnte nicht aktualisiert werden: {err}"))?;
    Ok(())
}

pub fn get_summaries(paths: &AppPaths, video_id: i64) -> AppResult<Vec<Summary>> {
    let conn = open_db(paths)?;
    let mut stmt = conn
        .prepare(
            r#"
            SELECT id, video_id, created_at, summary, provider, model, options
            FROM summaries
            WHERE video_id = ?1
            ORDER BY created_at DESC, uid DESC
            "#,
        )
        .map_err(|err| format!("Zusammenfassungen konnten nicht geladen werden: {err}"))?;
    let rows = stmt
        .query_map(params![video_id], row_to_summary)
        .map_err(|err| format!("Zusammenfassungen konnten nicht gelesen werden: {err}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("Zusammenfassung konnte nicht gelesen werden: {err}"))
}

pub fn delete_summary(paths: &AppPaths, id: i64) -> AppResult<()> {
    let mut conn = open_db(paths)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| format!("Zusammenfassung konnte nicht gelöscht werden: {err}"))?;
    let video_id: i64 = tx
        .query_row(
            "SELECT video_id FROM summaries WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|err| format!("Zusammenfassung konnte nicht gelöscht werden: {err}"))?
        .ok_or_else(|| "Zusammenfassung nicht gefunden".to_string())?;
    tx.execute("DELETE FROM summaries WHERE id = ?1", params![id])
        .map_err(|err| format!("Zusammenfassung konnte nicht gelöscht werden: {err}"))?;
    refresh_latest_summary(&tx, video_id, &now_canonical())?;
    tx.commit()
        .map_err(|err| format!("Zusammenfassung konnte nicht gelöscht werden: {err}"))?;
    Ok(())
}

pub fn update_transcript(
    paths: &AppPaths,
    id: i64,
    transcript: &str,
    chapters: Option<&str>,
    description: Option<&str>,
) -> AppResult<Video> {
    let conn = open_db(paths)?;
    let now = now_canonical();
    conn.execute(
        "UPDATE videos SET transcript = ?1, chapters = ?2, description = ?3, transcript_error = NULL, updated_at = ?4 WHERE id = ?5",
        params![transcript, chapters, description, now, id],
    )
    .map_err(|err| format!("Transkript konnte nicht gespeichert werden: {err}"))?;
    get_video(paths, id)?.ok_or_else(|| "Video nicht gefunden".to_string())
}

pub fn set_transcript_error(paths: &AppPaths, id: i64, error: &str) -> AppResult<Video> {
    let conn = open_db(paths)?;
    let now = now_canonical();
    conn.execute(
        "UPDATE videos SET transcript_error = ?1, updated_at = ?2 WHERE id = ?3 AND transcript IS NULL",
        params![error, now, id],
    )
    .map_err(|err| format!("Transkript-Fehler konnte nicht gespeichert werden: {err}"))?;
    get_video(paths, id)?.ok_or_else(|| "Video nicht gefunden".to_string())
}

const CHAT_COLUMNS: &str = "id, video_id, title, created_at, updated_at, context_options";

const CHAT_MESSAGE_COLUMNS: &str =
    "id, chat_id, role, content, tool_calls, tool_call_id, provider, model, created_at";

pub fn list_chats(paths: &AppPaths, video_id: i64) -> AppResult<Vec<Chat>> {
    let conn = open_db(paths)?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {CHAT_COLUMNS} FROM chats WHERE video_id = ?1 ORDER BY updated_at DESC, id DESC"
        ))
        .map_err(|err| format!("Chats konnten nicht geladen werden: {err}"))?;
    let rows = stmt
        .query_map(params![video_id], row_to_chat)
        .map_err(|err| format!("Chats konnten nicht gelesen werden: {err}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("Chat konnte nicht gelesen werden: {err}"))
}

pub fn get_chat(paths: &AppPaths, chat_id: i64) -> AppResult<Option<Chat>> {
    let conn = open_db(paths)?;
    conn.query_row(
        &format!("SELECT {CHAT_COLUMNS} FROM chats WHERE id = ?1"),
        params![chat_id],
        row_to_chat,
    )
    .optional()
    .map_err(|err| format!("Chat konnte nicht geladen werden: {err}"))
}

pub fn get_chat_messages(paths: &AppPaths, chat_id: i64) -> AppResult<Vec<ChatMessageRecord>> {
    let conn = open_db(paths)?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {CHAT_MESSAGE_COLUMNS} FROM chat_messages WHERE chat_id = ?1 \
             ORDER BY created_at, round_uid, position"
        ))
        .map_err(|err| format!("Chat-Nachrichten konnten nicht geladen werden: {err}"))?;
    let rows = stmt
        .query_map(params![chat_id], row_to_chat_message)
        .map_err(|err| format!("Chat-Nachrichten konnten nicht gelesen werden: {err}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("Chat-Nachricht konnte nicht gelesen werden: {err}"))
}

/// Speichert eine komplette Chat-Runde in genau einer Transaktion. `None` legt
/// einen neuen Chat an; `Some(id)` verlangt einen existierenden Chat, der zum
/// Video gehoert. Schlaegt irgendein Insert fehl, bleibt nichts zurueck.
pub fn append_chat_turn(
    paths: &AppPaths,
    video_id: i64,
    chat_id: Option<i64>,
    title: &str,
    messages: Vec<NewChatMessage>,
    context_options: Option<&ChatContextOptions>,
) -> AppResult<(Chat, Vec<ChatMessageRecord>)> {
    let mut conn = open_db(paths)?;
    let now = now_canonical();
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| format!("Chat konnte nicht gespeichert werden: {err}"))?;

    let video_exists = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM videos WHERE id = ?1)",
            params![video_id],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|err| format!("Video konnte nicht geprüft werden: {err}"))?
        == 1;
    if !video_exists {
        return Err("Video nicht gefunden".to_string());
    }

    let chat_id = match chat_id {
        Some(id) => {
            let owner = tx
                .query_row(
                    "SELECT video_id FROM chats WHERE id = ?1",
                    params![id],
                    |row| row.get::<_, i64>(0),
                )
                .optional()
                .map_err(|err| format!("Chat konnte nicht geprüft werden: {err}"))?;
            match owner {
                None => return Err("Chat wurde gelöscht".to_string()),
                Some(owner) if owner != video_id => {
                    return Err("Chat gehört nicht zu diesem Video".to_string())
                }
                Some(_) => id,
            }
        }
        None => {
            let options = context_options.cloned().unwrap_or_default();
            tx.execute(
                "INSERT INTO chats (uid, video_id, title, created_at, updated_at, context_options) \
                 VALUES (lower(hex(randomblob(16))), ?1, ?2, ?3, ?3, ?4)",
                params![video_id, title, now, serde_json::to_string(&options).ok()],
            )
            .map_err(|err| format!("Chat konnte nicht angelegt werden: {err}"))?;
            tx.last_insert_rowid()
        }
    };

    // Eine mitgegebene Auswahl ueberschreibt die gespeicherte - in derselben
    // Transaktion wie die Runde (Commit nach Erfolg).
    if let Some(options) = context_options {
        tx.execute(
            "UPDATE chats SET context_options = ?1 WHERE id = ?2",
            params![serde_json::to_string(options).ok(), chat_id],
        )
        .map_err(|err| format!("Kontext-Auswahl konnte nicht gespeichert werden: {err}"))?;
    }

    // Ein Aufruf = eine Runde (Übertragungseinheit des Syncs).
    let round_uid = sync::new_uid(&tx)?;
    let mut records = Vec::with_capacity(messages.len());
    for (position, message) in messages.into_iter().enumerate() {
        let tool_calls = message.tool_calls.as_ref().map(|value| value.to_string());
        tx.execute(
            r#"
            INSERT INTO chat_messages
                (chat_id, round_uid, position, role, content, tool_calls, tool_call_id,
                 provider, model, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            "#,
            params![
                chat_id,
                round_uid,
                position as i64,
                message.role,
                message.content,
                tool_calls,
                message.tool_call_id,
                message.provider,
                message.model,
                now
            ],
        )
        .map_err(|err| format!("Chat-Nachricht konnte nicht gespeichert werden: {err}"))?;
        records.push(ChatMessageRecord {
            id: tx.last_insert_rowid(),
            chat_id,
            role: message.role,
            content: message.content,
            tool_calls: message.tool_calls,
            tool_call_id: message.tool_call_id,
            provider: message.provider,
            model: message.model,
            created_at: now.clone(),
        });
    }

    tx.execute(
        "UPDATE chats SET updated_at = ?1 WHERE id = ?2",
        params![now, chat_id],
    )
    .map_err(|err| format!("Chat konnte nicht aktualisiert werden: {err}"))?;
    let chat = tx
        .query_row(
            &format!("SELECT {CHAT_COLUMNS} FROM chats WHERE id = ?1"),
            params![chat_id],
            row_to_chat,
        )
        .map_err(|err| format!("Chat konnte nicht geladen werden: {err}"))?;
    tx.commit()
        .map_err(|err| format!("Chat konnte nicht gespeichert werden: {err}"))?;
    Ok((chat, records))
}

pub fn delete_chat(paths: &AppPaths, chat_id: i64) -> AppResult<()> {
    let conn = open_db(paths)?;
    conn.execute("DELETE FROM chats WHERE id = ?1", params![chat_id])
        .map_err(|err| format!("Chat konnte nicht gelöscht werden: {err}"))?;
    Ok(())
}

fn row_to_chat(row: &Row<'_>) -> rusqlite::Result<Chat> {
    let options: Option<String> = row.get("context_options")?;
    Ok(Chat {
        id: row.get("id")?,
        video_id: row.get("video_id")?,
        title: row.get("title")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        context_options: parse_context_options(options.as_deref()),
    })
}

/// Gespeicherte Auswahl; NULL oder defektes JSON -> Standard.
fn parse_context_options(raw: Option<&str>) -> ChatContextOptions {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| serde_json::from_str(value).ok())
        .unwrap_or_default()
}

/// `chat_context_set`: Auswahl eines bestehenden Chats speichern.
pub fn set_chat_context(
    paths: &AppPaths,
    chat_id: i64,
    options: &ChatContextOptions,
) -> AppResult<Chat> {
    let conn = open_db(paths)?;
    let changed = conn
        .execute(
            "UPDATE chats SET context_options = ?1 WHERE id = ?2",
            params![serde_json::to_string(options).ok(), chat_id],
        )
        .map_err(|err| format!("Kontext-Auswahl konnte nicht gespeichert werden: {err}"))?;
    if changed == 0 {
        return Err("Chat wurde gelöscht".to_string());
    }
    get_chat(paths, chat_id)?.ok_or_else(|| "Chat wurde gelöscht".to_string())
}

fn row_to_chat_message(row: &Row<'_>) -> rusqlite::Result<ChatMessageRecord> {
    let tool_calls: Option<String> = row.get("tool_calls")?;
    Ok(ChatMessageRecord {
        id: row.get("id")?,
        chat_id: row.get("chat_id")?,
        role: row.get("role")?,
        content: row.get("content")?,
        tool_calls: tool_calls.and_then(|raw| serde_json::from_str(&raw).ok()),
        tool_call_id: row.get("tool_call_id")?,
        provider: row.get("provider")?,
        model: row.get("model")?,
        created_at: row.get("created_at")?,
    })
}

pub fn get_collections(paths: &AppPaths) -> AppResult<Vec<Collection>> {
    let conn = open_db(paths)?;
    let mut stmt = conn
        .prepare(
            r#"
            SELECT
                c.id,
                c.name,
                COUNT(vc.video_id) AS video_count,
                c.created_at,
                c.updated_at
            FROM collections c
            LEFT JOIN video_collections vc ON vc.collection_id = c.id
            GROUP BY c.id
            ORDER BY lower(c.name), c.created_at
            "#,
        )
        .map_err(|err| format!("Sammlungen konnten nicht geladen werden: {err}"))?;
    let rows = stmt
        .query_map([], row_to_collection)
        .map_err(|err| format!("Sammlungen konnten nicht gelesen werden: {err}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("Sammlung konnte nicht gelesen werden: {err}"))
}

pub fn create_collection(paths: &AppPaths, name: &str) -> AppResult<Collection> {
    let name = normalize_collection_name(name)?;
    let conn = open_db(paths)?;
    let now = now_canonical();
    conn.execute(
        "INSERT INTO collections (uid, name, created_at, updated_at) \
         VALUES (lower(hex(randomblob(16))), ?1, ?2, ?2)",
        params![name, now],
    )
    .map_err(|err| collection_write_error(err, "Sammlung konnte nicht angelegt werden"))?;
    get_collection(&conn, conn.last_insert_rowid())?
        .ok_or_else(|| "Sammlung nicht gefunden".to_string())
}

pub fn update_collection(paths: &AppPaths, id: i64, name: &str) -> AppResult<Collection> {
    let name = normalize_collection_name(name)?;
    let conn = open_db(paths)?;
    let now = now_canonical();
    let changed = conn
        .execute(
            "UPDATE collections SET name = ?1, updated_at = ?2 WHERE id = ?3",
            params![name, now, id],
        )
        .map_err(|err| collection_write_error(err, "Sammlung konnte nicht umbenannt werden"))?;
    if changed == 0 {
        return Err("Sammlung nicht gefunden".to_string());
    }
    get_collection(&conn, id)?.ok_or_else(|| "Sammlung nicht gefunden".to_string())
}

pub fn delete_collection(paths: &AppPaths, id: i64) -> AppResult<()> {
    let conn = open_db(paths)?;
    let changed = conn
        .execute("DELETE FROM collections WHERE id = ?1", params![id])
        .map_err(|err| format!("Sammlung konnte nicht gelöscht werden: {err}"))?;
    if changed == 0 {
        return Err("Sammlung nicht gefunden".to_string());
    }
    Ok(())
}

/// Setzt die Sammlungen eines Videos und schreibt nur echte Differenzen
/// (jede Zeilenänderung ist ein Outbox-Eintrag).
pub fn set_video_collections(
    paths: &AppPaths,
    video_id: i64,
    collection_ids: Vec<i64>,
) -> AppResult<Video> {
    let mut conn = open_db(paths)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| format!("Sammlungen konnten nicht gespeichert werden: {err}"))?;
    let exists = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM videos WHERE id = ?1)",
            params![video_id],
            |row| row.get::<_, bool>(0),
        )
        .map_err(|err| format!("Video konnte nicht geprüft werden: {err}"))?;
    if !exists {
        return Err("Video nicht gefunden".to_string());
    }

    let current: BTreeSet<i64> = get_video_collection_ids(&tx, video_id)?
        .into_iter()
        .collect();
    let wanted: BTreeSet<i64> = collection_ids.into_iter().collect();
    for removed in current.difference(&wanted) {
        tx.execute(
            "DELETE FROM video_collections WHERE video_id = ?1 AND collection_id = ?2",
            params![video_id, removed],
        )
        .map_err(|err| format!("Sammlungen konnten nicht aktualisiert werden: {err}"))?;
    }
    let now = now_canonical();
    for added in wanted.difference(&current) {
        tx.execute(
            "INSERT INTO video_collections (video_id, collection_id, created_at) VALUES (?1, ?2, ?3)",
            params![video_id, added, now],
        )
        .map_err(|err| collection_write_error(err, "Sammlung konnte nicht zugewiesen werden"))?;
    }
    tx.commit()
        .map_err(|err| format!("Sammlungen konnten nicht gespeichert werden: {err}"))?;

    get_video(paths, video_id)?.ok_or_else(|| "Video nicht gefunden".to_string())
}

/// Schaltet ein Video privat oder geteilt (docs/spec-sync.md, „Privat
/// schalten und freigeben“).
pub fn video_set_local_only(paths: &AppPaths, id: i64, local_only: bool) -> AppResult<()> {
    let mut conn = open_db(paths)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| format!("Video konnte nicht umgeschaltet werden: {err}"))?;
    let current: bool = tx
        .query_row(
            "SELECT local_only FROM videos WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|err| format!("Video konnte nicht umgeschaltet werden: {err}"))?
        .ok_or_else(|| "Video nicht gefunden".to_string())?;
    if current != local_only {
        if local_only {
            sync::privatize::make_private(&tx, id, true)?;
        } else {
            tx.execute(
                "UPDATE videos SET local_only = 0 WHERE id = ?1",
                params![id],
            )
            .map_err(|err| format!("Video konnte nicht umgeschaltet werden: {err}"))?;
            sync::outbox::seed(&tx, Some(id))?;
        }
    }
    tx.commit()
        .map_err(|err| format!("Video konnte nicht umgeschaltet werden: {err}"))
}

fn get_collection(conn: &Connection, id: i64) -> AppResult<Option<Collection>> {
    conn.query_row(
        r#"
        SELECT
            c.id,
            c.name,
            COUNT(vc.video_id) AS video_count,
            c.created_at,
            c.updated_at
        FROM collections c
        LEFT JOIN video_collections vc ON vc.collection_id = c.id
        WHERE c.id = ?1
        GROUP BY c.id
        "#,
        params![id],
        row_to_collection,
    )
    .optional()
    .map_err(|err| format!("Sammlung konnte nicht geladen werden: {err}"))
}

fn normalize_collection_name(name: &str) -> AppResult<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Sammlungsname darf nicht leer sein".to_string());
    }
    if trimmed.chars().count() > 80 {
        return Err("Sammlungsname darf höchstens 80 Zeichen lang sein".to_string());
    }
    Ok(trimmed.to_string())
}

fn collection_write_error(err: rusqlite::Error, fallback: &str) -> String {
    if let rusqlite::Error::SqliteFailure(error, _) = &err {
        if error.code == rusqlite::ErrorCode::ConstraintViolation {
            return "Sammlung existiert bereits oder ist ungültig".to_string();
        }
    }
    format!("{fallback}: {err}")
}

fn hydrate_video_collections(conn: &Connection, videos: &mut [Video]) -> AppResult<()> {
    let mut stmt = conn
        .prepare(
            "SELECT video_id, collection_id FROM video_collections ORDER BY video_id, collection_id",
        )
        .map_err(|err| format!("Video-Sammlungen konnten nicht geladen werden: {err}"))?;
    let rows = stmt
        .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
        .map_err(|err| format!("Video-Sammlungen konnten nicht gelesen werden: {err}"))?;

    let mut map: HashMap<i64, Vec<i64>> = HashMap::new();
    for row in rows {
        let (video_id, collection_id) =
            row.map_err(|err| format!("Video-Sammlung konnte nicht gelesen werden: {err}"))?;
        map.entry(video_id).or_default().push(collection_id);
    }

    for video in videos {
        video.collection_ids = map.remove(&video.id).unwrap_or_default();
    }
    Ok(())
}

fn get_video_collection_ids(conn: &Connection, video_id: i64) -> AppResult<Vec<i64>> {
    let mut stmt = conn
        .prepare(
            "SELECT collection_id FROM video_collections WHERE video_id = ?1 ORDER BY collection_id",
        )
        .map_err(|err| format!("Video-Sammlungen konnten nicht geladen werden: {err}"))?;
    let rows = stmt
        .query_map(params![video_id], |row| row.get::<_, i64>(0))
        .map_err(|err| format!("Video-Sammlungen konnten nicht gelesen werden: {err}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("Video-Sammlung konnte nicht gelesen werden: {err}"))
}

fn row_to_video(row: &Row<'_>) -> rusqlite::Result<Video> {
    let thumbnail_data: Option<Vec<u8>> = row.get("thumbnail_data")?;
    let chapters_raw: Option<String> = row.get("chapters")?;
    let thumbnail =
        thumbnail_data.map(|bytes| format!("data:image/jpeg;base64,{}", BASE64.encode(bytes)));
    let chapters = chapters_raw
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Vec<Chapter>>(raw).ok());

    Ok(Video {
        id: row.get("id")?,
        video_id: row.get("video_id")?,
        url: row.get("url")?,
        title: row.get("title")?,
        thumbnail_url: row.get("thumbnail_url")?,
        thumbnail,
        transcript: row.get("transcript")?,
        chapters,
        summary: row.get("summary")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        summary_provider: row.get("summary_provider")?,
        summary_model: row.get("summary_model")?,
        published_at: row.get("published_at")?,
        description: row.get("description")?,
        collection_ids: Vec::new(),
        transcript_error: row.get("transcript_error")?,
        has_transcript: row.get("has_transcript")?,
        has_summary: row.get("has_summary")?,
        local_only: row.get("local_only")?,
    })
}

fn row_to_collection(row: &Row<'_>) -> rusqlite::Result<Collection> {
    Ok(Collection {
        id: row.get("id")?,
        name: row.get("name")?,
        video_count: row.get("video_count")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn row_to_summary(row: &Row<'_>) -> rusqlite::Result<Summary> {
    Ok(Summary {
        id: row.get("id")?,
        video_id: row.get("video_id")?,
        created_at: row.get("created_at")?,
        summary: row.get("summary")?,
        provider: row.get("provider")?,
        model: row.get("model")?,
        options: row.get("options")?,
    })
}

/// Returns a sibling file path next to config.json (e.g. ai.json, auth.json, ai-catalog.json).
pub fn ai_data_file(paths: &AppPaths, name: &str) -> PathBuf {
    let dir = paths
        .config_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    dir.join(name)
}

pub fn ai_json_path(paths: &AppPaths) -> PathBuf {
    ai_data_file(paths, "ai.json")
}

pub fn auth_json_path(paths: &AppPaths) -> PathBuf {
    ai_data_file(paths, "auth.json")
}

pub fn ai_catalog_cache_path(paths: &AppPaths) -> PathBuf {
    ai_data_file(paths, "ai-catalog.json")
}

pub fn summary_presets_path(paths: &AppPaths) -> PathBuf {
    ai_data_file(paths, "summary-presets.json")
}

pub fn ui_state_path(paths: &AppPaths) -> PathBuf {
    ai_data_file(paths, "ui-state.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn temp_paths() -> (TempDir, AppPaths) {
        let temp = TempDir::new().unwrap();
        let paths = AppPaths {
            db_path: temp.path().join("videos.db"),
            config_path: temp.path().join("config.json"),
        };
        init_db(&paths).unwrap();
        (temp, paths)
    }

    fn sample_video(video_id: &str) -> NewVideo {
        NewVideo {
            video_id: video_id.into(),
            url: format!("https://www.youtube.com/watch?v={video_id}"),
            title: "Testvideo".into(),
            thumbnail_url: "https://example.com/t.jpg".into(),
            thumbnail_data: None,
            transcript: Some(r#"[{"text":"hi","start":0.0,"time":"0:00"}]"#.into()),
            chapters: None,
            published_at: None,
            description: None,
            transcript_error: None,
        }
    }

    #[test]
    fn summary_history_inserts_lists_and_deletes() {
        let (_temp, paths) = temp_paths();
        let video = insert_video(&paths, sample_video("abcdefghijk"), false).unwrap();

        let first = update_summary(
            &paths,
            video.id,
            "Erste Zusammenfassung",
            Some("OpenRouter"),
            Some("glm"),
            Some(r#"{"preset":"standard"}"#),
        )
        .unwrap();
        assert_eq!(first.summary.as_deref(), Some("Erste Zusammenfassung"));
        std::thread::sleep(std::time::Duration::from_millis(5));
        let second = update_summary(
            &paths,
            video.id,
            "Zweite Zusammenfassung",
            Some("OpenRouter"),
            Some("flash"),
            None,
        )
        .unwrap();
        assert_eq!(second.summary.as_deref(), Some("Zweite Zusammenfassung"));

        let history = get_summaries(&paths, video.id).unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].summary, "Zweite Zusammenfassung");
        assert_eq!(history[0].model.as_deref(), Some("flash"));
        assert_eq!(history[1].summary, "Erste Zusammenfassung");
        assert_eq!(
            history[1].options.as_deref(),
            Some(r#"{"preset":"standard"}"#)
        );

        delete_summary(&paths, history[0].id).unwrap();
        let remaining = get_summaries(&paths, video.id).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].summary, "Erste Zusammenfassung");
        let current = get_video(&paths, video.id).unwrap().unwrap();
        assert_eq!(current.summary.as_deref(), Some("Erste Zusammenfassung"));
        assert_eq!(current.summary_model.as_deref(), Some("glm"));

        delete_summary(&paths, remaining[0].id).unwrap();
        assert!(get_summaries(&paths, video.id).unwrap().is_empty());
        let cleared = get_video(&paths, video.id).unwrap().unwrap();
        assert!(cleared.summary.is_none());
        assert!(cleared.summary_provider.is_none());
        assert!(cleared.summary_model.is_none());
    }

    #[test]
    fn init_db_backfills_legacy_summaries_once() {
        let (_temp, paths) = temp_paths();
        let video = insert_video(&paths, sample_video("cdefghijklm"), false).unwrap();
        let conn = Connection::open(&paths.db_path).unwrap();
        conn.execute(
            "UPDATE videos SET summary = ?1, summary_provider = ?2, summary_model = ?3, updated_at = ?4 WHERE id = ?5",
            params![
                "Altbestand",
                "OpenRouter",
                "glm",
                "2026-01-02T03:04:05Z",
                video.id
            ],
        )
        .unwrap();
        drop(conn);

        assert!(get_summaries(&paths, video.id).unwrap().is_empty());
        init_db(&paths).unwrap();
        let history = get_summaries(&paths, video.id).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].summary, "Altbestand");
        assert_eq!(history[0].provider.as_deref(), Some("OpenRouter"));
        assert_eq!(history[0].model.as_deref(), Some("glm"));
        // Die Migration kanonisiert Zeitstempel vor dem Nachziehen.
        assert_eq!(history[0].created_at, "2026-01-02T03:04:05.000Z");

        init_db(&paths).unwrap();
        assert_eq!(get_summaries(&paths, video.id).unwrap().len(), 1);
    }

    #[test]
    fn delete_video_removes_summary_history() {
        let (_temp, paths) = temp_paths();
        let video = insert_video(&paths, sample_video("bcdefghijkl"), false).unwrap();
        update_summary(&paths, video.id, "Text", None, None, None).unwrap();
        assert_eq!(get_summaries(&paths, video.id).unwrap().len(), 1);

        delete_video(&paths, video.id).unwrap();
        assert!(get_video(&paths, video.id).unwrap().is_none());
        assert!(get_summaries(&paths, video.id).unwrap().is_empty());
    }

    #[test]
    fn delete_summary_rejects_unknown_id() {
        let (_temp, paths) = temp_paths();
        let error = delete_summary(&paths, 99).unwrap_err();
        assert!(error.contains("nicht gefunden"), "unexpected: {error}");
    }

    #[test]
    fn insert_video_with_transcript_error_persists_error() {
        let (_temp, paths) = temp_paths();
        let mut sample = sample_video("errvideo123");
        sample.transcript = None;
        sample.transcript_error =
            Some("LOGIN_REQUIRED: Sign in to confirm you're not a bot".into());

        let video = insert_video(&paths, sample, false).unwrap();
        assert!(video.transcript.is_none());
        assert_eq!(
            video.transcript_error.as_deref(),
            Some("LOGIN_REQUIRED: Sign in to confirm you're not a bot")
        );

        let fetched = get_video(&paths, video.id).unwrap().unwrap();
        assert!(fetched.transcript.is_none());
        assert_eq!(
            fetched.transcript_error.as_deref(),
            Some("LOGIN_REQUIRED: Sign in to confirm you're not a bot")
        );
    }

    #[test]
    fn set_transcript_error_then_update_transcript_clears_error() {
        let (_temp, paths) = temp_paths();
        let mut sample = sample_video("refreshvid1");
        sample.transcript = None;
        sample.transcript_error = None;
        let video = insert_video(&paths, sample, false).unwrap();
        assert_eq!(video.transcript_error, None);

        let updated = set_transcript_error(&paths, video.id, "Netzwerkfehler").unwrap();
        assert_eq!(updated.transcript_error.as_deref(), Some("Netzwerkfehler"));
        assert!(updated.transcript.is_none());

        let after_fetch = get_video(&paths, video.id).unwrap().unwrap();
        assert_eq!(
            after_fetch.transcript_error.as_deref(),
            Some("Netzwerkfehler")
        );

        let with_transcript = update_transcript(
            &paths,
            video.id,
            r#"[{"text":"hallo","start":0.0,"time":"0:00"}]"#,
            None,
            None,
        )
        .unwrap();
        assert!(with_transcript.transcript.is_some());
        assert_eq!(with_transcript.transcript_error, None);

        let final_video = get_video(&paths, video.id).unwrap().unwrap();
        assert!(final_video.transcript.is_some());
        assert_eq!(final_video.transcript_error, None);
    }

    #[test]
    fn migration_adds_transcript_error_column_to_legacy_db() {
        let temp = TempDir::new().unwrap();
        let paths = AppPaths {
            db_path: temp.path().join("videos.db"),
            config_path: temp.path().join("config.json"),
        };
        // Create legacy schema without transcript_error column
        {
            let conn = Connection::open(&paths.db_path).unwrap();
            conn.execute_batch(
                r#"
                CREATE TABLE videos (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    video_id TEXT NOT NULL UNIQUE,
                    url TEXT NOT NULL,
                    title TEXT NOT NULL,
                    thumbnail_url TEXT NOT NULL,
                    thumbnail_data BLOB,
                    transcript TEXT,
                    chapters TEXT,
                    summary TEXT,
                    summary_provider TEXT,
                    summary_model TEXT,
                    published_at TEXT,
                    description TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                "#,
            )
            .unwrap();
            conn.execute(
                r#"
                INSERT INTO videos (
                    video_id, url, title, thumbnail_url, transcript, created_at, updated_at
                ) VALUES ('legacy123', 'https://example.com', 'Old Video', 'https://example.com/t.jpg', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')
                "#,
                [],
            )
            .unwrap();
        }

        // Running init_db must migrate the table and add transcript_error column
        init_db(&paths).unwrap();

        let videos = get_videos(&paths).unwrap();
        assert_eq!(videos.len(), 1);
        assert_eq!(videos[0].video_id, "legacy123");
        assert_eq!(videos[0].transcript_error, None);
    }

    #[test]
    fn set_transcript_error_does_not_overwrite_existing_transcript() {
        let (_temp, paths) = temp_paths();
        let mut sample = sample_video("racevid1");
        sample.transcript = None;
        sample.transcript_error = None;
        let video = insert_video(&paths, sample, false).unwrap();

        let with_transcript = update_transcript(
            &paths,
            video.id,
            r#"[{"text":"fertig","start":0.0,"time":"0:00"}]"#,
            None,
            None,
        )
        .unwrap();
        let expected_updated_at = with_transcript.updated_at.clone();

        // Late arrival of error (e.g. parallel race condition)
        let after_late_error =
            set_transcript_error(&paths, video.id, "Später Netzwerkfehler").unwrap();
        assert_eq!(after_late_error.transcript_error, None);
        assert_eq!(
            after_late_error.transcript.as_deref(),
            Some(r#"[{"text":"fertig","start":0.0,"time":"0:00"}]"#)
        );
        assert_eq!(after_late_error.updated_at, expected_updated_at);

        let fetched = get_video(&paths, video.id).unwrap().unwrap();
        assert_eq!(fetched.transcript_error, None);
        assert_eq!(
            fetched.transcript.as_deref(),
            Some(r#"[{"text":"fertig","start":0.0,"time":"0:00"}]"#)
        );
        assert_eq!(fetched.updated_at, expected_updated_at);
    }

    #[test]
    fn insert_video_forces_transcript_error_to_none_when_transcript_is_some() {
        let (_temp, paths) = temp_paths();
        let mut sample = sample_video("bothsome1");
        sample.transcript = Some(r#"[{"text":"vorhanden","start":0.0,"time":"0:00"}]"#.into());
        sample.transcript_error = Some("Widersprüchlicher Fehler".into());

        let video = insert_video(&paths, sample, false).unwrap();
        assert!(video.transcript.is_some());
        assert_eq!(video.transcript_error, None);

        let fetched = get_video(&paths, video.id).unwrap().unwrap();
        assert!(fetched.transcript.is_some());
        assert_eq!(fetched.transcript_error, None);
    }

    #[test]
    fn hydrate_video_collections_preserves_order_and_handles_multiple_videos() {
        let (_temp, paths) = temp_paths();
        let v1 = insert_video(&paths, sample_video("vid11111111"), false).unwrap();
        let v2 = insert_video(&paths, sample_video("vid22222222"), false).unwrap();
        let v3 = insert_video(&paths, sample_video("vid33333333"), false).unwrap();

        let c1 = create_collection(&paths, "Sammlung A").unwrap();
        let c2 = create_collection(&paths, "Sammlung B").unwrap();
        let c3 = create_collection(&paths, "Sammlung C").unwrap();

        set_video_collections(&paths, v1.id, vec![c3.id, c1.id]).unwrap();
        set_video_collections(&paths, v3.id, vec![c2.id]).unwrap();

        let videos = get_videos(&paths).unwrap();
        let fetched_v1 = videos.iter().find(|v| v.id == v1.id).unwrap();
        let fetched_v2 = videos.iter().find(|v| v.id == v2.id).unwrap();
        let fetched_v3 = videos.iter().find(|v| v.id == v3.id).unwrap();

        assert_eq!(fetched_v1.collection_ids, vec![c1.id, c3.id]);
        assert_eq!(fetched_v2.collection_ids, Vec::<i64>::new());
        assert_eq!(fetched_v3.collection_ids, vec![c2.id]);
    }

    #[test]
    fn get_videos_returns_compact_objects_while_get_video_returns_full_content() {
        let (_temp, paths) = temp_paths();
        let mut sample1 = sample_video("compact1111");
        sample1.transcript = Some("Full transcript text".into());
        sample1.chapters = Some(r#"[{"time":"0:00","start":0.0,"title":"Intro"}]"#.into());
        sample1.description = Some("Full description".into());
        let v1 = insert_video(&paths, sample1, false).unwrap();
        update_summary(
            &paths,
            v1.id,
            "Full summary text",
            Some("OpenRouter"),
            Some("model-x"),
            None,
        )
        .unwrap();

        let mut sample2 = sample_video("compact2222");
        sample2.transcript = None;
        sample2.chapters = None;
        sample2.description = None;
        let v2 = insert_video(&paths, sample2, false).unwrap();

        // get_videos returns compact objects
        let list = get_videos(&paths).unwrap();
        let list_v1 = list.iter().find(|v| v.id == v1.id).unwrap();
        let list_v2 = list.iter().find(|v| v.id == v2.id).unwrap();

        assert!(list_v1.transcript.is_none());
        assert!(list_v1.chapters.is_none());
        assert!(list_v1.summary.is_none());
        assert!(list_v1.description.is_none());
        assert!(list_v1.has_transcript);
        assert!(list_v1.has_summary);

        assert!(list_v2.transcript.is_none());
        assert!(list_v2.chapters.is_none());
        assert!(list_v2.summary.is_none());
        assert!(list_v2.description.is_none());
        assert!(!list_v2.has_transcript);
        assert!(!list_v2.has_summary);

        // get_video returns full objects
        let detail_v1 = get_video(&paths, v1.id).unwrap().unwrap();
        assert_eq!(
            detail_v1.transcript.as_deref(),
            Some("Full transcript text")
        );
        assert!(detail_v1.chapters.is_some());
        assert_eq!(detail_v1.summary.as_deref(), Some("Full summary text"));
        assert_eq!(detail_v1.description.as_deref(), Some("Full description"));
        assert!(detail_v1.has_transcript);
        assert!(detail_v1.has_summary);
    }

    #[test]
    fn empty_string_transcript_and_summary_yield_false_flags() {
        let (_temp, paths) = temp_paths();
        let mut sample = sample_video("empty_str_vid");
        sample.transcript = Some("".into());
        let video = insert_video(&paths, sample, false).unwrap();
        update_summary(&paths, video.id, "", None, None, None).unwrap();

        let list = get_videos(&paths).unwrap();
        let list_v = list.iter().find(|v| v.id == video.id).unwrap();
        assert!(!list_v.has_transcript);
        assert!(!list_v.has_summary);

        let detail = get_video(&paths, video.id).unwrap().unwrap();
        assert_eq!(detail.transcript.as_deref(), Some(""));
        assert_eq!(detail.summary.as_deref(), Some(""));
        assert!(!detail.has_transcript);
        assert!(!detail.has_summary);
    }
}
