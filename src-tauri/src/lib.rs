mod agent_handoff;
mod ai;
#[cfg(debug_assertions)]
mod automation;
mod chat;
mod chat_final;
mod chat_prompt;
mod chat_runs;
mod commands;
mod frontend_server;
mod models;
mod storage;
mod summarize;
mod summary_presets;
mod sync;
mod ui_state;
mod websearch;
mod youtube;

use std::fs;
use std::io;

use std::sync::Arc;

use storage::AppPaths;
use tauri::{Emitter, Manager};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "linux")]
    force_x11_backend_on_wayland();

    // Freier Port fuer den lokalen Frontend-Server, siehe `frontend_server`.
    let frontend_port = match frontend_server::pick_free_port() {
        Ok(port) => Some(port),
        Err(error) => {
            eprintln!(
                "Kein freier Port fuer den lokalen Frontend-Server: {error}; das Fenster \
                 nutzt das eingebaute Asset-Protokoll, der YouTube-Player kann dort scheitern."
            );
            None
        }
    };

    let mut builder = tauri::Builder::default();
    if let Some(port) = frontend_port {
        builder = builder.plugin(
            tauri_plugin_localhost::Builder::new(port)
                .host(frontend_server::HOST)
                .build(),
        );
    }

    builder
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            let app_dir = app.path().app_data_dir().map_err(setup_error)?;
            fs::create_dir_all(&app_dir).map_err(setup_error)?;

            let paths = AppPaths {
                db_path: app_dir.join("videos.db"),
                config_path: app_dir.join("config.json"),
            };

            storage::init_db(&paths).map_err(setup_error)?;
            crate::ai::migration::ensure_migrated(&paths);

            // AI state: config service + auth store (0600) + shared HTTP client for catalog/chat
            // Kein Total-Timeout: Zusammenfassungen streamen oft laenger als
            // eine Minute; Hänger fangen connect_timeout/read_timeout ab.
            let ai_http: reqwest::Client = reqwest::Client::builder()
                .user_agent("Mozilla/5.0 YouTubeSummarizer/0.1")
                .connect_timeout(std::time::Duration::from_secs(20))
                .read_timeout(std::time::Duration::from_secs(60))
                .build()
                .map_err(setup_error)?;
            let ai_config = std::sync::Mutex::new(crate::ai::config::AiConfigService::load(&paths));
            let ai_auth = std::sync::Mutex::new(crate::ai::auth::AuthStore::load(&paths));
            app.manage(ai_http);
            app.manage(ai_config);
            app.manage(ai_auth);

            // Sync: ohne aktive Einstellungen kein Netzwerkzugriff (siehe
            // `SyncEngine::tick`).
            let handle = app.handle().clone();
            let sync_engine = Arc::new(
                sync::engine::SyncEngine::new(
                    paths.clone(),
                    Box::new(move |event| {
                        let result = match event {
                            sync::engine::SyncEvent::Status(status) => {
                                handle.emit("sync://status", status)
                            }
                            sync::engine::SyncEvent::Applied(applied) => {
                                handle.emit("sync://applied", applied)
                            }
                        };
                        if let Err(error) = result {
                            eprintln!("Sync-Event konnte nicht gesendet werden: {error}");
                        }
                    }),
                )
                .map_err(setup_error)?,
            );
            app.manage(sync_engine.clone());
            tauri::async_runtime::spawn(sync::engine::SyncEngine::background_loop(sync_engine));

            app.manage(paths);
            app.manage(chat::ChatRuns::default());

            #[cfg(debug_assertions)]
            {
                let managed_paths = app.state::<AppPaths>().inner().clone();
                automation::start(managed_paths);
            }

            frontend_server::create_main_window(app, frontend_port)?;

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // New AI commands (folio port)
            commands::ai_catalog_get,
            commands::ai_catalog_refresh,
            commands::ai_config_get,
            commands::ai_provider_enable,
            commands::ai_model_toggle,
            commands::ai_custom_upsert,
            commands::ai_custom_delete,
            commands::ai_custom_models_fetch,
            commands::ai_default_model_set,
            commands::ai_auth_set,
            commands::ai_auth_remove,
            commands::ai_auth_status,
            commands::ai_model_chat_test,
            commands::get_videos,
            commands::get_collections,
            commands::create_collection,
            commands::update_collection,
            commands::delete_collection,
            commands::set_video_collections,
            commands::get_video_detail,
            commands::add_video,
            commands::refresh_transcript,
            commands::summarize_video,
            commands::delete_video,
            commands::summary_presets_list,
            commands::summary_preset_save,
            commands::summary_preset_delete,
            commands::get_summaries,
            commands::delete_summary,
            ui_state::ui_state_get,
            ui_state::ui_state_set,
            // Video-Chat (Etappe 1)
            chat::chat_list,
            chat::chat_messages,
            chat::chat_delete,
            chat::chat_send,
            chat::chat_cancel,
            chat::chat_context_set,
            websearch::web_search_config_get,
            websearch::web_search_config_set,
            websearch::web_search_test,
            // Agenten-Uebergabe (Stufe 1)
            agent_handoff::agent_config_get,
            agent_handoff::agent_config_set,
            agent_handoff::agent_prepare,
            agent_handoff::agent_preview,
            sync::commands::sync_config_get,
            sync::commands::sync_config_set,
            sync::commands::sync_test,
            sync::commands::sync_now,
            sync::commands::sync_status,
            sync::commands::sync_rebaseline,
            sync::commands::video_set_local_only
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// WebKitGTK/GTK3 beherrscht keine fraktionale Display-Skalierung. Laeuft der
/// Compositor mit einem nicht-ganzzahligen Scale (gemessen unter Hyprland mit
/// 1.25), bekommt der Client stattdessen den aufgerundeten Ganzzahlwert 2 —
/// und die Ebenen driften auseinander: tao rechnet mit einer Fenstergroesse,
/// die das Fenster nie hatte (2400x1426 statt 948x1038 physisch), WebKit
/// layoutet im physischen Pixelraum (945 CSS-Pixel), waehrend GTK die
/// Mausereignisse im logischen Raum (758) liefert. Sichtbar wird das als
/// verschobene Klickflaeche: Bedienelemente am rechten Rand — Zahnrad,
/// Fensterknoepfe — sind gar nicht mehr erreichbar.
///
/// Ueber XWayland stimmen alle Ebenen wieder ueberein (scale_factor 1, Layout
/// und Eingabe im selben Raum). Ein WebView-Zoom als Gegenrechnung reicht
/// nicht, das wurde gemessen.
///
/// `YOUTUBE_SUMMARIZER_KEEP_WAYLAND=1` erzwingt den nativen Wayland-Pfad.
#[cfg(target_os = "linux")]
fn force_x11_backend_on_wayland() {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return;
    }
    if std::env::var("YOUTUBE_SUMMARIZER_KEEP_WAYLAND").as_deref() == Ok("1") {
        return;
    }
    // Ohne erreichbaren X-Server gaebe es nichts, worauf umgestellt werden
    // koennte - GTK wuerde dann beim Start scheitern statt nur falsch zu
    // skalieren. Sitzungen ohne XWayland bleiben deshalb unangetastet.
    if std::env::var_os("DISPLAY").is_none() {
        return;
    }
    std::env::set_var("GDK_BACKEND", "x11");
}

fn setup_error(message: impl ToString) -> Box<dyn std::error::Error> {
    Box::new(io::Error::new(io::ErrorKind::Other, message.to_string()))
}
