//! Geraetelokaler UI-Zustand: Einstellungen des Zusammenfassen-Dialogs und
//! der Modell-/Websuche-Wahl im Chat.
//!
//! Store: `ui-state.json` im App-Data-Dir, ein JSON-Objekt mit hoechstens den
//! Schluesseln aus [`KEYS`]. Frueher lagen diese Werte im `localStorage` der
//! WebView; seit der Port des lokalen Frontend-Servers bei jedem Start neu
//! gewaehlt wird, aendert sich der Origin und `localStorage` waere jedes Mal
//! leer. Der Zustand wird nicht synchronisiert.
//!
//! Lesen ist tolerant: eine fehlende, unlesbare oder kaputte Datei ergibt den
//! leeren Zustand (das Frontend setzt dann seine Defaults), ungueltige Eintraege
//! werden einzeln verworfen. Schreiben aendert genau einen Schluessel unter
//! einem Lock (Lesen, Aendern, atomar Schreiben), damit ein Schluessel den
//! anderen nicht ueberschreibt.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::Mutex;

use serde_json::{Map, Value};
use tauri::State;

use crate::storage::{self, AppPaths, AppResult};

pub const SUMMARY_SETTINGS_KEY: &str = "summarySettings";
pub const CHAT_MODEL_KEY: &str = "chatModel";
pub const CHAT_WEB_SEARCH_KEY: &str = "chatWebSearch";
pub const KEYS: [&str; 3] = [SUMMARY_SETTINGS_KEY, CHAT_MODEL_KEY, CHAT_WEB_SEARCH_KEY];

/// Obergrenze fuer einen serialisierten Wert; die echten Werte sind wenige
/// hundert Bytes gross.
pub const VALUE_MAX_BYTES: usize = 64 * 1024;

pub type UiState = Map<String, Value>;

static UI_STATE_LOCK: Mutex<()> = Mutex::new(());

fn lock_store() -> std::sync::MutexGuard<'static, ()> {
    UI_STATE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Prueft Schluessel und Wert. `null` ist immer erlaubt und loescht den
/// Schluessel.
pub fn validate(key: &str, value: &Value) -> AppResult<()> {
    if !KEYS.contains(&key) {
        return Err(format!("Unbekannter UI-Zustand '{key}'"));
    }
    if value.is_null() {
        return Ok(());
    }
    let type_ok = match key {
        SUMMARY_SETTINGS_KEY => value.is_object(),
        CHAT_MODEL_KEY => value.is_string(),
        CHAT_WEB_SEARCH_KEY => value.is_boolean(),
        _ => false,
    };
    if !type_ok {
        return Err(format!("Ungültiger Wert für UI-Zustand '{key}'"));
    }
    let size = serde_json::to_vec(value)
        .map(|bytes| bytes.len())
        .unwrap_or(usize::MAX);
    if size > VALUE_MAX_BYTES {
        return Err(format!(
            "UI-Zustand '{key}' ist zu groß ({size} Bytes, erlaubt {VALUE_MAX_BYTES})"
        ));
    }
    Ok(())
}

pub fn load(paths: &AppPaths) -> UiState {
    load_from(&storage::ui_state_path(paths))
}

/// Liest den Zustand; scheitert nie.
pub fn load_from(path: &Path) -> UiState {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return UiState::new(),
        Err(err) => {
            eprintln!(
                "UI-Zustand konnte nicht gelesen werden, es gelten die Standardwerte: {}: {err}",
                path.display()
            );
            return UiState::new();
        }
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return UiState::new();
    }
    match serde_json::from_str::<Value>(trimmed) {
        Ok(Value::Object(entries)) => entries
            .into_iter()
            .filter(|(key, value)| !value.is_null() && validate(key, value).is_ok())
            .collect(),
        Ok(_) | Err(_) => {
            eprintln!(
                "UI-Zustand ist ungültig, es gelten die Standardwerte: {}",
                path.display()
            );
            UiState::new()
        }
    }
}

pub fn set(paths: &AppPaths, key: &str, value: Value) -> AppResult<UiState> {
    set_in(&storage::ui_state_path(paths), key, value)
}

/// Setzt (oder loescht bei `null`) genau einen Schluessel und gibt den neuen
/// Gesamtzustand zurueck. Eine kaputte Datei wird dabei durch einen gueltigen
/// Zustand ersetzt: es ist reiner UI-Zustand, und sonst liesse sich nie wieder
/// etwas speichern.
pub fn set_in(path: &Path, key: &str, value: Value) -> AppResult<UiState> {
    validate(key, &value)?;
    let _guard = lock_store();
    let mut state = load_from(path);
    if value.is_null() {
        state.remove(key);
    } else {
        state.insert(key.to_string(), value);
    }
    crate::ai::config::save_json_atomic(path, &state)
        .map_err(|err| format!("UI-Zustand konnte nicht gespeichert werden: {err}"))?;
    Ok(state)
}

#[tauri::command]
pub fn ui_state_get(paths: State<'_, AppPaths>) -> UiState {
    let _guard = lock_store();
    load(&paths)
}

#[tauri::command]
pub fn ui_state_set(paths: State<'_, AppPaths>, key: String, value: Value) -> AppResult<UiState> {
    set(&paths, &key, value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    fn temp_store() -> (TempDir, std::path::PathBuf) {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("ui-state.json");
        (temp, path)
    }

    #[test]
    fn missing_file_yields_empty_state() {
        let (_temp, path) = temp_store();
        assert!(load_from(&path).is_empty());
    }

    #[test]
    fn empty_file_yields_empty_state() {
        let (_temp, path) = temp_store();
        fs::write(&path, "  \n").unwrap();
        assert!(load_from(&path).is_empty());
    }

    #[test]
    fn corrupt_file_yields_empty_state_and_is_replaced_on_write() {
        let (_temp, path) = temp_store();
        fs::write(&path, "{ not json").unwrap();
        assert!(load_from(&path).is_empty());

        let state = set_in(&path, CHAT_MODEL_KEY, json!("x")).unwrap();
        assert_eq!(state.get(CHAT_MODEL_KEY), Some(&json!("x")));
        assert_eq!(load_from(&path), state);
    }

    #[test]
    fn non_object_file_yields_empty_state() {
        let (_temp, path) = temp_store();
        fs::write(&path, "[1, 2, 3]").unwrap();
        assert!(load_from(&path).is_empty());
    }

    #[test]
    fn round_trip_keeps_all_keys() {
        let (_temp, path) = temp_store();
        let settings = json!({
            "detail": "short",
            "lang": "german",
            "useChapters": "no",
            "model": "[\"openai\",\"gpt-4o\"]",
            "presetId": "tutorial",
            "modules": { "tables": false, "mermaid": true }
        });
        set_in(&path, SUMMARY_SETTINGS_KEY, settings.clone()).unwrap();
        set_in(&path, CHAT_MODEL_KEY, json!("[\"openai\",\"gpt-4o-mini\"]")).unwrap();
        set_in(&path, CHAT_WEB_SEARCH_KEY, json!(true)).unwrap();

        let loaded = load_from(&path);
        assert_eq!(loaded.get(SUMMARY_SETTINGS_KEY), Some(&settings));
        assert_eq!(
            loaded.get(CHAT_MODEL_KEY),
            Some(&json!("[\"openai\",\"gpt-4o-mini\"]"))
        );
        assert_eq!(loaded.get(CHAT_WEB_SEARCH_KEY), Some(&json!(true)));
        assert_eq!(loaded.len(), 3);
    }

    #[test]
    fn writing_one_key_leaves_the_others_untouched() {
        let (_temp, path) = temp_store();
        set_in(&path, SUMMARY_SETTINGS_KEY, json!({ "detail": "detailed" })).unwrap();
        set_in(&path, CHAT_WEB_SEARCH_KEY, json!(true)).unwrap();

        set_in(&path, CHAT_MODEL_KEY, json!("m1")).unwrap();
        set_in(&path, CHAT_MODEL_KEY, json!("m2")).unwrap();
        set_in(&path, CHAT_WEB_SEARCH_KEY, json!(false)).unwrap();

        let loaded = load_from(&path);
        assert_eq!(
            loaded.get(SUMMARY_SETTINGS_KEY),
            Some(&json!({ "detail": "detailed" }))
        );
        assert_eq!(loaded.get(CHAT_MODEL_KEY), Some(&json!("m2")));
        assert_eq!(loaded.get(CHAT_WEB_SEARCH_KEY), Some(&json!(false)));
    }

    #[test]
    fn null_removes_only_that_key() {
        let (_temp, path) = temp_store();
        set_in(&path, CHAT_MODEL_KEY, json!("m1")).unwrap();
        set_in(&path, CHAT_WEB_SEARCH_KEY, json!(true)).unwrap();
        let state = set_in(&path, CHAT_MODEL_KEY, Value::Null).unwrap();
        assert!(!state.contains_key(CHAT_MODEL_KEY));
        assert_eq!(
            load_from(&path).get(CHAT_WEB_SEARCH_KEY),
            Some(&json!(true))
        );
    }

    #[test]
    fn rejects_unknown_keys_wrong_types_and_oversized_values() {
        let (_temp, path) = temp_store();
        assert!(set_in(&path, "other", json!("x")).is_err());
        assert!(set_in(&path, SUMMARY_SETTINGS_KEY, json!("text")).is_err());
        assert!(set_in(&path, CHAT_MODEL_KEY, json!(1)).is_err());
        assert!(set_in(&path, CHAT_WEB_SEARCH_KEY, json!("1")).is_err());
        let huge = "x".repeat(VALUE_MAX_BYTES);
        assert!(set_in(&path, CHAT_MODEL_KEY, json!(huge)).is_err());
        assert!(!path.exists(), "abgelehnte Werte duerfen nichts schreiben");
    }

    #[test]
    fn invalid_entries_in_the_file_are_dropped_individually() {
        let (_temp, path) = temp_store();
        fs::write(
            &path,
            r#"{"chatModel": 5, "chatWebSearch": true, "unknown": 1, "summarySettings": null}"#,
        )
        .unwrap();
        let loaded = load_from(&path);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded.get(CHAT_WEB_SEARCH_KEY), Some(&json!(true)));
    }
}
