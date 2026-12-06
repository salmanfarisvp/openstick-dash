//! SQLite: SMS archive, contacts, settings.

use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    db.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         CREATE TABLE IF NOT EXISTS messages (
             id       INTEGER PRIMARY KEY,
             number   TEXT    NOT NULL,
             text     TEXT    NOT NULL,
             ts       INTEGER NOT NULL,
             outgoing INTEGER NOT NULL,
             state    TEXT    NOT NULL,
             error    TEXT,
             read     INTEGER NOT NULL DEFAULT 0,
             mm_key   TEXT UNIQUE
         );
         CREATE INDEX IF NOT EXISTS messages_number_ts ON messages(number, ts);
         CREATE TABLE IF NOT EXISTS contacts (
             id     INTEGER PRIMARY KEY,
             name   TEXT NOT NULL,
             number TEXT NOT NULL UNIQUE,
             note   TEXT NOT NULL DEFAULT ''
         );
         CREATE TABLE IF NOT EXISTS sessions (
             token   TEXT PRIMARY KEY,
             user    TEXT NOT NULL,
             expires INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS settings (
             key   TEXT PRIMARY KEY,
             value TEXT NOT NULL
         );",
    )?;
    Ok(db)
}

pub fn setting(db: &Connection, key: &str) -> Option<String> {
    db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
}

#[allow(dead_code)]
pub fn set_setting(db: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2",
        params![key, value],
    )?;
    Ok(())
}
