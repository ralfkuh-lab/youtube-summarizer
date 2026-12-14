//! Lokaler HTTP-Server fuer das Frontend und das Hauptfenster.
//!
//! Der YouTube-Player braucht einen echten `http://`-Origin (sonst YouTube-
//! Fehler 153), deshalb liefert `tauri-plugin-localhost` die Assets aus. Der
//! Port wird bei jedem Start frei gewaehlt: ein fester Port kann von Windows
//! reserviert sein (`netsh int ipv4 show excludedportrange protocol=tcp`), dann
//! bliebe das Fenster leer.
//!
//! Das Plugin (2.3.2) bindet `tiny_http::Server::http("localhost:<port>")` in
//! einem eigenen Thread und bricht bei einem Fehler nur diesen Thread ab. Der
//! Fensteraufbau wartet deshalb, bis der Server Verbindungen annimmt, und
//! weicht sonst auf das eingebaute Asset-Protokoll aus, mit Fehlermeldung auf
//! stderr und im Statusbereich des Fensters.

use std::io;
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use tauri::{App, WebviewUrl, WebviewWindowBuilder};

/// Host, den das Plugin bindet (sein Default) und den die Fenster-URL nutzt.
pub const HOST: &str = "localhost";
pub const MAIN_WINDOW_LABEL: &str = "main";
/// Das Plugin bildet `/` nicht auf `index.html` ab (Commit 11baef8).
const ENTRY_PATH: &str = "/index.html";
const STARTUP_TIMEOUT: Duration = Duration::from_secs(5);
const CONNECT_TIMEOUT: Duration = Duration::from_millis(200);
const RETRY_INTERVAL: Duration = Duration::from_millis(25);

/// Setzt das Frontend ein globales Flag, zeigt es den Hinweis im Statusbereich.
const UNAVAILABLE_SCRIPT: &str = "window.__YTS_LOCAL_SERVER_UNAVAILABLE__ = true;";

/// Waehlt einen freien Port. Gebunden wird wie im Plugin ueber den Namen
/// `localhost`: `TcpListener::bind` probiert die aufgeloesten Adressen in
/// derselben Reihenfolge wie `tiny_http` und nimmt die erste, die klappt. So
/// ist der Port auf genau der Adresse frei, die das Plugin danach bindet.
pub fn pick_free_port() -> io::Result<u16> {
    let listener = TcpListener::bind((HOST, 0))?;
    let port = listener.local_addr()?.port();
    drop(listener);
    Ok(port)
}

pub fn entry_url(port: u16) -> String {
    format!("http://{HOST}:{port}{ENTRY_PATH}")
}

/// Wartet, bis auf `localhost:<port>` etwas Verbindungen annimmt.
pub fn wait_until_reachable(port: u16, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if is_reachable(port) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(RETRY_INTERVAL);
    }
}

fn is_reachable(port: u16) -> bool {
    let Ok(addrs) = (HOST, port).to_socket_addrs() else {
        return false;
    };
    addrs
        .into_iter()
        .any(|addr| TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).is_ok())
}

/// Baut das Hauptfenster aus seiner Konfiguration in `tauri.conf.json`
/// (`"create": false`); nur die URL kommt von hier.
pub fn create_main_window(app: &App, port: Option<u16>) -> Result<(), Box<dyn std::error::Error>> {
    let mut config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == MAIN_WINDOW_LABEL)
        .cloned()
        .ok_or("Fensterkonfiguration 'main' fehlt in tauri.conf.json")?;

    let server_url = match port {
        Some(port) if wait_until_reachable(port, STARTUP_TIMEOUT) => Some(entry_url(port)),
        Some(port) => {
            eprintln!(
                "Lokaler Frontend-Server antwortet nicht auf {}; das Fenster nutzt \
                 stattdessen das eingebaute Asset-Protokoll, der YouTube-Player kann \
                 dort scheitern.",
                entry_url(port)
            );
            None
        }
        None => None,
    };

    let unavailable = server_url.is_none();
    config.url = match server_url {
        Some(url) => {
            println!("FRONTEND_URL={url}");
            WebviewUrl::External(url.parse()?)
        }
        None => WebviewUrl::App("index.html".into()),
    };

    let mut builder = WebviewWindowBuilder::from_config(app.handle(), &config)?;
    if unavailable {
        builder = builder.initialization_script(UNAVAILABLE_SCRIPT);
    }
    builder.build()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picked_port_is_bindable_again_on_localhost() {
        let port = pick_free_port().unwrap();
        assert_ne!(port, 0);
        let listener = TcpListener::bind((HOST, port)).unwrap();
        assert_eq!(listener.local_addr().unwrap().port(), port);
    }

    #[test]
    fn entry_url_points_at_index_html() {
        assert_eq!(entry_url(4321), "http://localhost:4321/index.html");
    }

    #[test]
    fn reachability_follows_the_listener() {
        let listener = TcpListener::bind((HOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(wait_until_reachable(port, Duration::from_millis(500)));
        drop(listener);
        assert!(!wait_until_reachable(port, Duration::from_millis(100)));
    }
}
