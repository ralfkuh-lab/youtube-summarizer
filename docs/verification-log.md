# Verification Log

Ausgelagert aus `TODO.md` (2026-09-20), damit der Startkontext der Agenten klein bleibt.
Neue Einträge oben anfügen; `TODO.md` führt nur den jeweils letzten Stand.

- 2026-12-24: Titel-Fallback für Videos mit deaktiviertem Einbetten (Opus 5.6, ohne Delegation): oEmbed antwortet dort
  mit 401, `add_video_impl` nimmt den Titel nun aus `videoDetails.title` der Watch-Seite. Unit-Test für
  `title_from_html`, ignorierter Netztest `adds_video_with_embedding_disabled` (IddbKvjYdL4, Titel und Transkript) grün.
  Gates: `cargo fmt --check`, `npm run build`, nach Rebase auf f36a165 `cargo test` 407 bestanden/5 ignoriert,
  `npm run test:ui` 163/163. Am 2026-12-25 `npm run tauri -- build` aus 568c962, Binary aus dem deb
  mit isoliertem Profil unter Xvfb gestartet (`FRONTEND_URL` nach ca. 1 s, HTTP 200), danach installiert.
  YouTube-Wiedergabe über den neuen Port unter Linux nicht geprüft.

- 2026-12-14 (Windows 11, Fable 5.2 als Orchestrator, Opus 5.5 als Implementierer): Die installierte App zeigte
  `ERR_CONNECTION_REFUSED`, weil Windows den festen Port 14220 reserviert hatte (Ausschlussbereich 14193-14292 in
  `netsh int ipv4 show excludedportrange protocol=tcp`). Der Frontend-Server nimmt jetzt bei jedem Start einen
  freien Port (`src-tauri/src/frontend_server.rs`), das Hauptfenster entsteht im Code, die Capability erlaubt
  `http://localhost:*` (gegen `RemoteUrlPattern` aus tauri-utils 2.9.0 geprüft: beliebiger Localhost-Port ja,
  andere Hosts, https und 127.0.0.1 nein). Die drei `localStorage`-Werte (`summarySettings`, `chatModel`,
  `chatWebSearch`) liegen in `ui-state.json` (`src-tauri/src/ui_state.rs`, `src/ui-state.ts`), ohne Übernahme der
  alten Werte. Gates vom Orchestrator wiederholt: `cargo fmt --check`, `cargo test` 401 bestanden/4 ignoriert,
  `npm run build`, `npm run test:ui` 163/163, `npm run tauri -- build` (NSIS, MSI). Release-Exe mit eigenem
  WebView2-Profil gestartet: Fenster lädt `http://localhost:30315/index.html` (HTTP 200, Listener auf `::1`),
  Status „Bereit“, 317 Videos, `ui_state_get` antwortet. NSIS-Installer still über die Benutzerinstallation
  gelegt; der erste Start direkt danach endete ohne Fenster und ohne Eintrag im Ereignisprotokoll (Ursache
  ungeklärt), der zweite lief normal (`FRONTEND_URL=http://localhost:37430/index.html`, HTTP 200). Nicht geprüft: Ausweichpfad ohne Server (eingebautes
  Asset-Protokoll mit Statushinweis), YouTube-Wiedergabe auf dem neuen Port, Linux und macOS.

- 2026-10-23 (Windows 11, Opus 5.5): `origin/main` per Fast-Forward auf 12856dd gezogen, `npm run tauri -- build`
  (NSIS, MSI), NSIS-Installer still über die Benutzerinstallation gelegt; App vom Maintainer geprüft.
  Offener Windows-Punkt erledigt: Die eingebauten PowerShell-Vorlagen wurden über den echten `prepare`-Pfad
  aufgelöst und in Windows PowerShell 5.1.22621 und pwsh 7.4.1 ausgeführt (per `Invoke-Expression`, gleicher
  Parser wie beim Einfügen; Stub-EXEs für claude/codex/agy/grok/pi protokollieren Arbeitsverzeichnis und
  Argumente). Grün: alle fünf Vorlagen, Pfade mit `'`, `$(…)`, `[x]`, Backticks, `; & %TEMP% $HOME`, Umlauten;
  fehlendes Arbeitsverzeichnis startet keinen Agenten; keine Injektion. Befund behoben: PowerShell beendet
  Single-Quote-Strings auch an `‘ ’ ‚ ‛` (U+2018–U+201B), Prompt oder Pfad mit `’` ergab einen Syntaxfehler;
  `shell_quote` verdoppelt diese Zeichen jetzt (Test Q10, danach in beiden Versionen grün). Bekannte Grenze:
  Windows PowerShell 5.1 verliert `"` im Prompt beim Aufruf nativer Programme, pwsh 7 nicht (in der Spec
  dokumentiert). `workdir_base_resolution` und `a9a_…_string_oracle` setzten Linux-Pfade bzw. POSIX voraus und
  scheiterten unter Windows; jetzt plattformneutral. Gates: `cargo fmt --check`, `cargo test` 389 bestanden/
  4 ignoriert, `npm run build`, `npm run test:ui` 160/160 (Chrome).

- 2026-10-17: Agent-Übergabe kopiert standardmäßig den Prompt (Opus 5.5, ohne Delegation; niedriges Risiko, kein
  externes Review). `agent_prepare` liefert zusätzlich `prompt` (Kontextdatei eingesetzt, Zeilenumbrüche erhalten);
  Dialog zuerst mit Radio-Umschalter (vom Maintainer installiert und funktional abgenommen), dann auf Wunsch
  klassische Reiter „Prompt | Kommando“ über einem bearbeitbaren Ausgabefeld mit fester Höhe, Vorlage im
  Kommando-Tab (kompakt). Tableiste der Detailansicht ebenfalls auf klassische Reiter umgestellt, Suchleiste mit
  Inhaltshintergrund. Rust-Test
  `prompt_keeps_line_breaks_and_names_the_context_file`, UI-Tests G3b–G3d, G1/G2/G2b/G6/G26 auf den Prompt umgestellt.
  Gates: `cargo fmt --check`, `cargo test` 393 bestanden/4 ignoriert, `npm run build`, `npm run test:ui` 160/160,
  `npm run tauri -- build` (deb, rpm, AppImage). Dialog per Chromium-Screenshot geprüft, nicht unter WebKitGTK.

- 2026-10-11: Suche im Tab (`src/find.ts`, Opus 5.5): Strg+F, F3/Umschalt+F3, Enter/Umschalt+Enter, Esc, Lupen-Button
  in der Tab-Leiste; Hervorhebung über die CSS Custom Highlight API (DOM unverändert), erneute Suche bei
  Inhaltsänderung per MutationObserver (auch neue Chat-Nachrichten). Tests F1–F4. Im UI-Test-Harness ist
  das Vite-File-Watching abgeschaltet (`watch: null`), weil parallele Läufe das Inotify-Limit erschöpft hatten
  (ENOSPC). Gates: `npm run build`, `npm run test:ui` parallel 156/156, `npm run tauri -- build` (deb, rpm, AppImage).
  Kein Rust-Code geändert, `cargo test` daher nicht gelaufen.
  Maintainer-Test in der installierten App: Suche funktioniert, nur im Transkript fehlte die Hervorhebung.
  Ursache (per WebKit2GTK-4.1-Offscreen-Render nachgestellt): WebKitGTK malt `::highlight()` nicht in nackten
  Textknoten eines Flex-Containers (`.ts-line`). Fix: Snippet-Text in eigenem `<span>`; Test F5. Danach
  `npm run test:ui` 157/157 und `npm run tauri -- build` grün.

- 2026-10-09: Chat: Tool-Ergebnisse früherer Runden werden beim Senden auf 2 000 Zeichen gekürzt
  (WEB-RESULT-Delimiter bleiben geschlossen, nur vollständige Schlusszeilen zählen); Tool-Calling gilt als
  vorhanden außer bei `tool_call: false`. Implementierung DeepSeek V4.1 Flash; Referenzfälle R1–R10, L8,
  U25/U66/U67 mit Mutationsnachweisen. Erstreview GPT-6.1 Sol, Kreuzreview GPT-6 Astra (eigene Fälle:
  gefälschte/halbe Delimiter, CRLF, gemischte Runden), Nachprüfung Sol – keine offenen Befunde.
  Oberfläche (Opus 5.5): Inline-SVG-Icons (`src/icons.ts`), Leerzustände, Fokus-/Hover-/Disabled-/Busy-Stile,
  Live-Werkzeugschritte als SVG; Tests U-ST1–U-ST7; Review Sol ohne blockierende/wichtige Befunde.
  Settings-UI (DeepSeek): 25 Playwright-Tests U-AI1–U-AI20, U-WS1–U-WS5 statt vitest/jsdom; dabei gefundene
  Fehler behoben (doppelter Submit-Listener im Custom-Provider-Dialog, Pflichtfelder ohne Frontend-Prüfung,
  Präfix „Error: “). Gates auf dem zusammengeführten Stand: `cargo test` 392 bestanden/4 ignoriert,
  `cargo fmt --check`, `npm run build`, `node --test --test-concurrency=1 tests/ui/*.test.mjs` 151/152
  (U14 Start-Timeout in `harness.mjs`, einzeln grün; unter Parallel-Last wechselnde Start-Timeouts),
  `npm run tauri -- build` (deb, rpm, AppImage).

- 2026-09-24: Sync zwischen mehreren Rechnern (`docs/spec-sync.md`). Plan in vier Runden von GPT-6
  Astra geprüft (Revisionen 1–4.1; Kernänderungen: uid je Existenz, endgültige Grabsteine, Privatisieren
  als Grabstein plus neu identifizierte private Kopie, Zwei-Phasen-Push, Zurückstellen). Implementierung:
  `sync-proto` Orchestrator (Opus 5.5), Client und Server je eine Opus-5.5-Session, UI DeepSeek V4.1 Flash.
  Reviews: GPT-6 Sol (Server 5 Befunde, Client 3 + 1 aus der Nachprüfung, alle behoben und nachgeprüft),
  Kreuzreview GPT-6 Astra (2 neue Befunde beim Alias-Merge, behoben, nachgeprüft: abnahmefähig).
  Gates: `src-tauri` `cargo test` 381 bestanden/4 ignoriert (C1–C23, E1–E24 gegen den in-process-Server
  per HTTP, Mutationsnachweise), `sync-server` 35 + 4, `sync-proto` 9, `cargo fmt --check`, clippy
  (Server), `npm run build`, `npm run test:ui` 115, `npm run tauri -- build`. Migration einer Kopie der
  echten DB verlustfrei (Zeilen, ids, Inhalte, neueste Summaries gleich). Deployment auf den VPS
  (`/docker/youtube-sync/`, LE-Zertifikat, UID 10001, Backup), andere Dienste weiter 200. Live-Test mit zwei
  Datenverzeichnissen gegen den VPS: B übernahm den kompletten Bestand von A identisch; danach Server-Daten
  zurückgesetzt und Geräte `privat-pc`/`firma` neu angelegt. UI per Screenshot geprüft (nur Mock).

- 2026-09-20 (Nachtrag 2): Zweite Rückmeldung des Maintainers: kurzes Datumsformat mit Uhrzeit
  (`utils.formatShortDateTime`, gemeinsam für Chat-Liste, Chat-Kontextwähler und Übergabe-Dialog),
  Chat-Zeilen einzeilig mit Auslassung, Tooltip mit der vollständigen ersten Frage (neues Feld
  `available.chats[].firstQuestion`, auf 1000 Zeichen begrenzt; H7 erweitert), neuer Fall G35; U35 auf
  das neue Datumsformat umgestellt. `cargo fmt --check`, `cargo test` (299 bestanden, 4 ignoriert),
  `npm run build`, `npm run test:ui` (104 Fälle; im Gesamtlauf U35 rot wegen des alten Datumsformats,
  nach der Umstellung gezielt grün, Gesamtlauf danach nicht wiederholt), `npm run tauri -- build` grün;
  Screenshot geprüft.

- 2026-09-20 (Nachtrag): Rückmeldung des Maintainers aus der installierten App: Haken und Beschriftung
  standen untereinander (`.modal-content label` erzwingt Spaltenlayout und schlug `.chat-context-choice`),
  „Kontext“ stand gleichrangig neben seinen Untergruppen, Radios überflüssig. Vom Orchestrator umgebaut:
  eigene Klassen `agent-context-*`, „Kontext“ als Feldbeschriftung, Radios entfernt (`null` erscheint als
  angehakte neueste Version), Shell-Hinweis an „Kommando“. Tests G12/G14/G28–G30/G32 umgestellt, neu G33
  (Altbestand) und G34 (Haken und Text auf einer Höhe, per `boundingBox`). `npm run build`,
  `npm run test:ui` (103 bestanden), `npm run tauri -- build` grün; Screenshot des Dialogs geprüft
  (`AGENT_DIALOG_SCREENSHOT=<pfad>` im Fall G34). Lehre: Mock-UI-Tests belegen kein Layout — bei neuen
  Dialogen vor der Abnahme einen Screenshot ansehen.

- 2026-09-20: Kontextauswahl im Übergabe-Dialog (Spec Revision 3 in `docs/spec-agent-handoff.md`) und
  Eigennamen-Hinweis. Implementierung DeepSeek, Reviews Gemini und GLM 5.3 Flash (paralleler Vergleich),
  Nachprüfung Gemini. Korrekturpaket K1–K5: Auswahlzustand synchron geführt (Geminis Befund: schnelle
  Klickfolgen überschrieben sich; G28–G30), Mock-Vorbelegung aus der Konfiguration (G31), Leeres nicht
  wählbar (H13–H15), „1 Nachricht“, Drahtform-Test, Tastaturfokus (G32). Gates vom Orchestrator
  nachgefahren: `cargo fmt --check`, `cargo test` (299 bestanden, 4 ignoriert), `npm run build`,
  `npm run test:ui` (101 bestanden; ein früherer Lauf parallel zu Änderungen des Implementierers hatte
  zwei Timeouts G18/U18, am Endstand nicht reproduziert), `npm run tauri -- build` (deb 11:39).
  Mutationsnachweise H3, H4, H8, H13, G13, G19, G28, G29, G32 in `/tmp/yts-mut-ctx` laut
  `.herd/impl-ctx-bericht.md` (vom Orchestrator nicht einzeln nachgefahren). Nativer Durchlauf mit
  `npm run tauri dev` (isolierte Datenkopie, danach gelöscht) über `POST /api/agent-handoff/161`:
  Vorbelegung `{true,null,[]}` (17 727 Zeichen), Auswahl `[999999,1]` → `[]` mit Abwahl-Hinweis und
  ohne Eigennamen-Hinweis (1 062 Zeichen), Auswahl `[155,154]`+Chat 3 → zwei SUMMARY-Blöcke älteste
  zuerst mit eigenen Delimitern und ein CHAT-Block. Nicht nativ geprüft: der Dialog unter WebKitGTK.
  Dev-App beendet.

- 2026-09-19 (Abschluss des Tages): Gesamtstand nach Agenten-Übergabe (inkl. Review-Korrekturen)
  und Live-Anzeige vom Orchestrator geprüft: `cargo fmt --check`, `cargo test` (282 bestanden,
  4 ignoriert), `npm run build`, `npm run test:ui` (84 bestanden), `npm run tauri -- build`
  (deb von 21:37) grün. Nativer Backend-Durchlauf der Agenten-Übergabe über die Automation-API
  (isolierte Daten, Arbeitspfad mit Leerzeichen und Apostroph): Kontextdatei mit festem Kopf und
  Delimiter-Blöcken, `cd`-Teil landet im Arbeitsverzeichnis; Agent nicht gestartet,
  Zwischenablage der gebauten App nicht geprüft. Live-Anzeige per Screenshot mit simulierter
  Event-Folge geprüft, nicht mit echtem Modell. Kein Dev-Server aktiv.
- 2026-09-19 (spät): Agenten-Übergabe, Etappe 1 (Spec Revision 2) umgesetzt. `cargo fmt --check`,
  `cargo test` (275 bestanden, 4 ignoriert), `npm run build`, `npm run test:ui` (74 bestanden) und
  `npm run tauri -- build` grün. Fünf Mutationsnachweise (S1, Q2/Q3, Q6/Q9, A4, C2) in einer Kopie
  unter `/tmp/yts-mut-agent-ds` rot, Referenzläufe grün. Kein nativer Durchlauf mit
  Zwischenablage/Terminal, kein Agent gestartet; die PowerShell-Vorlage ist nicht ausgeführt.
  Kein Dev-Server oder Tauri-Prozess läuft.
- 2026-09-19 (Nachtrag): Korrekturpaket zur Agenten-Übergabe (H1–H9 aus dem Review) umgesetzt:
  U+2028/U+2029 gelten als Steuerzeichen, relativer `workdirBase` wird gegen Home aufgelöst, die
  Dialog-Hinweiszeile hängt am Kopiererfolg, Videowechsel und schneller Vorlagenwechsel verwerfen
  veraltete Antworten, reservierte Windows-Namen gelten für den ganzen Slug, `defaultPrompt` in der
  Ansicht (Platzhalter + „Standard-Prompt übernehmen“), Tabulator im Prompt wird zu einem Leerzeichen,
  Chat-Blöcke nach `created_at` aufsteigend, Vorlagenformular im Anfangszustand verborgen.
  Bericht: `.herd/impl-agent-korrekturen-bericht.md`. Gates grün (`cargo fmt --check`,
  `cargo test` 282, `npm run build`, `npm run test:ui` 84); `npm run tauri -- build` macht der
  Orchestrator. Sechs Rust- und sechs UI-Mutationen in `/tmp` rot belegt, Repo unmutiert.
- 2026-09-19 (abends): Etappe 3 und Praxistest-Paket abgenommen. `cargo fmt --check`,
  `cargo test` (230 bestanden, 4 ignoriert), `npm run build`, `npm run test:ui`
  (62 bestanden), `npm run tauri -- build` grün. Kein nativer Durchlauf mit echtem Modell
  nach diesen Paketen durch den Agenten; der Maintainer testet die installierte App
  (Websuche funktioniert laut Rückmeldung; offen: abgeschnittene Live-Anzeige, siehe TODO).
  Kein Dev-Server aktiv.
- 2026-09-19: Korrekturpaket aus Review (Grok) und Kreuzreview (Gemini) zu Etappe 3
  (G1–G7): `isChatContextValid` wertet „Neueste“ ohne Transkript als gültig, wenn eine
  Zusammenfassung existiert (Enter prüft dieselbe Bedingung), `first_dsml_position` rechnet
  Byte-Offsets in Unicode-Skalare um (keine Panik bei Multibyte-Text), ungeschlossene
  Backticks/Zäune verschlucken den Rest nicht mehr, hartes Budget von 7 Provider-Requests pro
  Frage mit gemerktem 400/422-Rückfall, Tool-Anzeige ohne Delimiter und App-Schlusszeile,
  Popover schließt beim Videowechsel (`aria-expanded`), X8-Limit nach dem Aussortieren,
  Testnummern eindeutig (U51/U56/U57), U32-Delay 1000 ms. Neue Tests L19/L20, g2/g3/g4, U52–U55.
  Gates: `cargo fmt --check` sauber, `cargo test` (230 bestanden, 4 ignoriert, ohne Warnungen),
  `npm run build`, `npm run test:ui` (62 bestanden) und `npm run tauri -- build` grün.
  Mutationsbelege M-G2 (Panik) und M-G4 (8. Request) im Bericht
  `.herd/impl-3-korrekturen-2-bericht.md`. Installation per
  `sudo dpkg -i youtube-summarizer.deb` steht beim Maintainer aus.

- 2026-09-19: Nachbesserung zum Praxistest-Paket (N1/N2): `looks_like_tool_markup` entfernt
  vorab Markdown-Codeblöcke und Inline-Code und erkennt Markup nur noch am Textanfang, als
  reines `name`/`arguments`-JSON oder bei `|DSML|` mit < 200 Zeichen Vorspann (keine
  Fehlalarme mehr bei Erklärtexten über Tool-Calling); Aufklapp-Marker der Tool-Schritte
  sichtbar (▶/▼, Pointer, Hover; Fehler-Schritte ohne Marker/Pointer). Tests: L18 erweitert,
  U50 neu. Gates: `cargo fmt --check` sauber, `cargo test` (222 bestanden, 4 ignoriert),
  `npm run build`, `npm run test:ui` (58 bestanden) und `npm run tauri -- build` grün.
  Mutationsbelege M13/M14 im Bericht `.herd/impl-2c-bericht.md` (Abschnitt „Nachbesserung“).
  Installation per `sudo dpkg -i youtube-summarizer.deb` steht beim Maintainer aus.

- 2026-09-19: Korrekturpaket aus dem ersten Praxistest (F0–F3): Kontext-Button ohne
  doppeltes Präfix, Schlussanfrage der Websuche mit `tool_choice: "none"` + nicht
  gespeicherter Abschluss-Nachricht (Rückfall ohne `tools` bei 400/422) und
  Sicherheitsnetz `looks_like_tool_markup` (genau eine Wiederholung, sonst
  `Das Modell hat nach der Recherche keine Antwort geliefert …`), Budget im
  `WEB_SEARCH_PROMPT_ADDENDUM` und Schlusszeile an der letzten Tool-Nachricht der Runde 5;
  Tool-Schritte als je ein `<details>` mit Label im `<summary>` plus Gruppenzeile
  `Recherche · N Schritte`; Websuche-Einstellungen mit Platzhalter „z. B. …“ und
  Hinweis „Bitte zuerst eine SearXNG-URL eintragen“ statt Backend-Fehler. Neue Tests
  L13–L18, U45–U49. Gates: `cargo fmt --check` sauber, `cargo test` (222 bestanden,
  4 ignoriert, ohne Warnungen), `npm run build`, `npm run test:ui` (57 bestanden) und
  `npm run tauri -- build` grün. Mutationsbeleg M13 (ohne Markup-Erkennung) → L13/L14/L17
  rot. Bericht: `.herd/impl-2c-bericht.md`. Installation per
  `sudo dpkg -i youtube-summarizer.deb` steht beim Maintainer aus.

- 2026-09-19: Korrekturen Etappe 3 (E1–E3): Versionen im Kontext-Popover sind jetzt
  **Checkboxen** (Mehrfachauswahl bis 5, „Neueste“/„Keine“ als Radios, letzte Checkbox
  abgewählt → „Neueste“; Hinweis „Höchstens 5 Zusammenfassungen“), kompakte
  Button-Beschriftung mit vollem Text im `title` (`Kontext: Transkript + 2 Zus.`), Popover
  öffnet linksbündig unter dem Kontext-Button und bleibt im Viewport, Laufregister nach
  `src-tauri/src/chat_runs.rs` ausgelagert (`chat.rs` jetzt 502 Zeilen). Tests U42–U45.
  Gates: `cargo fmt --check` sauber, `cargo test` (216 bestanden, 4 ignoriert, ohne
  Warnungen), `npm run build`, `npm run test:ui` (52 bestanden) und `npm run tauri -- build`
  grün. Mutationsbeleg M13 (Radio statt Checkbox) → U42/U43 rot. Bericht:
  `.herd/impl-3-korrekturen-bericht.md`. Installation per
  `sudo dpkg -i youtube-summarizer.deb` steht beim Maintainer aus.

- 2026-09-19: Video-Chat Etappe 3 (Kontext-Wähler): Spalte `chats.context_options`
  (nachgerüstet per `ensure_table_column`, X12), `ChatContextOptions` in Modell/Chat,
  `ChatContext::resolve` (gewählte Versionen älteste zuerst, fremde/gelöschte IDs entfallen,
  max. 5, `NO_TRANSCRIPT_ADDENDUM`, `Kein Kontext gewählt …`), eindeutige Delimiter je
  Geschwisterblock, Optionen werden mit der Runde gespeichert (X10) und `chat_context_set`;
  Frontend-Popover `#chatContextBtn`/`#chatContextMenu` (`src/chat-context.ts`), U5
  präzisiert (Eingabe ohne Transkript nutzbar, wenn eine Zusammenfassung existiert). Tests
  X1–X12 und U35–U41. Gates: `cargo fmt --check` sauber, `cargo test` (216 bestanden,
  4 ignoriert, ohne Warnungen), `npm run build`, `npm run test:ui` (48 bestanden) und
  `npm run tauri -- build` grün. Mutationsbelege M11 (X3/X11) und M12 (X10) in
  `/tmp/yts-mut-3-ds`. Bericht: `.herd/impl-3-bericht.md`. Installation per
  `sudo dpkg -i youtube-summarizer.deb` steht beim Maintainer aus.

- 2026-09-19: Abnahme Etappe 2 Video-Chat (Websuche). Nativer Durchlauf mit
  `npm run tauri dev` (isoliertes `XDG_DATA_HOME`, danach gelöscht) über die
  Automation-API gegen OpenRouter `deepseek/deepseek-v4.1-flash` und das lokale SearXNG
  (`http://127.0.0.1:8080`): fünf Tool-Runden (6 Suchen, 5 Seitenabrufe), Schlussanfrage
  ohne `tools`, Antwort trennt Video- und Web-Aussagen mit verlinkten Quellen;
  Folgefrage ohne Websuche auf den Tool-Verlauf funktioniert. Der native Lauf fand vor den
  beiden 2b-Korrekturpaketen statt; danach nur Gates: `cargo fmt --check`, `cargo test`
  (203 bestanden, 4 ignoriert), `npm run build`, `npm run test:ui` (41 bestanden),
  `npm run tauri -- build` erfolgreich. Nicht nativ geprüft: Chat-Tab selbst (Streaming,
  Tool-Aktivität, Stopp). Kein Dev-Server aktiv.
- 2026-09-19: Video-Chat Korrekturpaket 2 zu Etappe 2b (Opus/Grok): Schluss-Tags lösen
  keinen Gerüst-Skip mehr aus (D1), unabgeschlossene Gerüst-Elemente behalten ihren Inhalt
  (nur Rohtext wird verworfen, D2), entfernte Tags trennen Wörter (Inline-Ausnahmen, D3),
  rohe Kontextteile werden einmal je `chat_send_impl` vorgehalten und nur entliehen (D4,
  `ExtraParts`), Frontend kürzt Labels nach Codepunkten (D5). Gates: `cargo fmt --check`
  sauber, `cargo test` (203 bestanden, 4 ignoriert, ohne Warnungen), `npm run build`,
  `npm run test:ui` (41 bestanden) und `npm run tauri -- build` grün. Mutationsbelege im
  Bericht `.herd/impl-2b-korrekturen-2-bericht.md`. Installation per
  `sudo dpkg -i youtube-summarizer.deb` steht beim Maintainer aus.

- 2026-09-19: Video-Chat Korrekturpaket Etappe 2b (Grok/Gemini/Opus/Orchestrator):
  Kontextblöcke werden vor **jeder** Provider-Anfrage neu gebaut (Tool-Ergebnisse der Runde
  fließen in die Delimiter ein, Transkript einmal pro Runde), feste Modell-Fehlertexte ohne
  Fremdtext (+200-Zeichen-Kürzung und `=`-Neutralisierung), Abbruch mitten im Tool-Aufruf
  (250-ms-Abfrage), eindeutige `tool_call`-IDs, Events nur für ausgeführte Aufrufe
  (`kind` um `other`), klare Meldung bei leerer Schlussantwort; `websearch.rs` in
  `fetch`/`search`/`tools` aufgeteilt; HTML-Extraktor mit `>`-Rückfall, leeren Kommentaren,
  Seitengerüst-Skip und linearen Laufzeittests; Frontend: Aktivitätszeilen aktualisieren
  statt verdoppeln, Tool-Schritte an ihrer Assistant-Nachricht (über `tool_call_id`) mit
  lesbaren Kopfzeilen und bereinigtem Inhalt. Gates: `cargo fmt --check` sauber, `cargo test`
  (197 bestanden, 3 ignoriert, ohne Warnungen), `npm run build` und `npm run test:ui`
  (40 bestanden) grün, `npm run tauri -- build` erfolgreich. Mutationsbelege M6/M7/M8 und
  M10 in `/tmp/yts-mut-2b-ds`. Bericht: `.herd/impl-2b-korrekturen-bericht.md`.
  Installation per `sudo dpkg -i youtube-summarizer.deb` steht beim Maintainer aus.

- 2026-09-19: Video-Chat Etappe 2b (Websuche am Chat): Frontend-Modulschnitt
  (`src/chat-state.ts`, `src/chat-render.ts`), `websearch.json` mit Commands
  `web_search_config_get/set/test`, Tool-Schleife in `chat.rs` (max. 5 Runden, max. 4
  Calls, Schlussanfrage ohne `tools`, feste Fehlertexte, `WEB RESULT`-Verpackung,
  Commit nach Erfolg), Event `ai:chat_tool`, `webSearch` in `chat_send` und in
  `POST /api/chat/<id>`, Einstellungs-Tab „Websuche“ (`src/websearch-settings.ts`),
  Chat-Schalter `#chatWebSearch`, Tool-Aktivität und eingeklappte Tool-Schritte im
  Verlauf. Tests L1–L10 (+L8b/L10b) und U25–U31. Gates: `cargo fmt --check` sauber,
  `cargo test` (192 bestanden, 3 ignoriert), `npm run build` und `npm run test:ui`
  (37 bestanden) grün, `npm run tauri -- build` erfolgreich. Mutationsbelege M6 (L1),
  M7 (L6), M8 (L5) in `/tmp/yts-mut-2b`. Bericht: `.herd/impl-2b-bericht.md`.
  Installation per `sudo dpkg -i youtube-summarizer.deb` steht beim Maintainer aus;
  kein Dev-Server oder Tauri-Prozess gestartet.

- 2026-09-19: Video-Chat Korrekturpaket 2 zu Etappe 2a (Nachprüfungen Opus/Grok):
  `html_to_text` ist jetzt ein einziger Vorwärtsdurchlauf (vorab letztes `>`, letztes
  Kommentarende, letzte Abschluss-Tags; anführungsbewusstes Tag-Ende; Rohtext ohne
  Abschluss wird bis zum nächsten `<` verworfen), Extraktion läuft per `spawn_blocking`
  (Q1); der Kindprozess-Helfer der Proxy-Tests prüft die Ausgabe („test result: ok.
  1 passed“), damit ein Tippfehler im Testnamen nicht fälschlich grün ist (Q2); der
  SearXNG-Client läuft **immer** ohne System-Proxy (Q3); leere `tool_calls` werden
  weggelassen (Q4); S12 prüft Content-Types case-insensitiv, S13b belegt den Abbruch
  mitten im Stream (Q5). Gates: `cargo fmt --check` sauber, `cargo test` (174 bestanden,
  3 ignoriert), `npm run build` und `npm run test:ui` (30 bestanden) grün. Mutationsbeleg
  M9 (naive Variante → Laufzeittest rot) in `/tmp/yts-mut-2a`. Bericht:
  `.herd/impl-2a-korrekturen-2-bericht.md`. Kein Dev-Server oder Tauri-Prozess gestartet.

- 2026-09-19: Video-Chat Korrekturpaket 2a (Reviews Grok/Gemini/Opus): `fetch_page` und die
  lokale Suche ohne System-Proxy (`no_proxy`) – `HTTP_PROXY` konnte Resolver-Filter und
  Adressprüfung umgehen (K1, Test S17 über einen Kindprozess); NAT64-Regeln korrigiert
  (`64:ff9b:1::/48` komplett gesperrt, `64:ff9b::/96` exakt 96 Bit, IPv4-translated, `fec0::/10`)
  samt Präfixgrenzen (K2/K3); `web_search` ohne automatische Redirects mit eigenem Fehlertext
  und `no_proxy` für lokale Instanzen (K4); `content: null` nur noch bei Assistant mit
  nichtleeren `tool_calls` (K5); leere `tools` werden weggelassen (K6); Abschluss-/Abbruchpfade
  getestet (T11–T14, K7); 30-s-Gesamtbudget (K8); eigene Fehlertexte für fehlenden
  Content-Type, 3xx ohne Location und leeren Text (K9); `html_to_text` mit Kommentaren,
  nacktem `<`, unabgeschlossenen Blöcken und Blockumbrüchen (K10). Gates: `cargo fmt --check`
  sauber, `cargo test` (170 bestanden, 3 ignoriert), `npm run build` und `npm run test:ui`
  (30 bestanden, unverändert) grün. Mutationsbelege M4 (S17 rot ohne `no_proxy`) und
  M5 (S16 rot bei verschobener 172.16/12-Grenze) in `/tmp/yts-mut-2a`. Bericht:
  `.herd/impl-2a-korrekturen-bericht.md`. Kein Dev-Server oder Tauri-Prozess gestartet.

- 2026-09-19: Video-Chat Etappe 2a (Tool-Calling im Client + Webtools, noch nicht an
  die Chat-Schleife angeschlossen): `ChatMessage.content` ist jetzt `Option<String>` mit
  `tool_calls`/`tool_call_id` (leerer Text → JSON `null`, T9), gemeinsame Stream-Bausteine
  in `ai/client.rs` (`read_sse_stream`, `send_chat_request`, `SseStep`), neu
  `ai/tool_stream.rs` (Delta-Zusammenbau nach `index`, JSON-Fallback) und `websearch.rs`
  (Adresssperren inkl. eingebettetem IPv4, eigener DNS-Resolver mit Filter, manuelle
  Redirects, 2-MB-Limit, HTML→Text) mit Tests T1–T10 und S1–S16. Gates: `cargo fmt --check`
  sauber, `cargo test` (152 bestanden, 1 ignoriert), `npm run build` und `npm run test:ui`
  (30 bestanden, unverändert) grün. Mutationsnachweise M1 (T4 rot), M2 (S4/S5/S6 rot),
  M3 (S10 rot) in `/tmp/yts-mut-2a`. Bericht: `.herd/impl-2a-bericht.md`. Etappe 2b
  (Schleife L1–L6, `websearch.json`, Einstellungs-Tab, Chat-UI für Tool-Aktivität) folgt.
  Kein Dev-Server oder Tauri-Prozess gestartet.

- 2026-09-19: Abnahme Etappe 1 Video-Chat. Nativer Durchlauf mit `npm run tauri dev`
  (isoliertes `XDG_DATA_HOME` mit Kopie von DB und Konfiguration, danach gelöscht) über
  die Automation-API gegen OpenRouter `deepseek/deepseek-v4.1-flash`: Antwort mit
  Zeitstempeln aus dem Transkript, Folgerunde kennt den Verlauf, Fehlerwortlaute für
  fremde Chat-ID und leere Frage, nach Neustart Chat mit 4 Nachrichten vorhanden.
  Nicht nativ geprüft: Chat-Tab selbst (Streaming-Events, Stopp). Dev-App beendet.
- 2026-09-19: Video-Chat Korrekturpaket 2 (Nachprüfung zu Etappe 1): Entwürfe gehören
  jetzt zum verlassenen Chat (`stashChatDraft`/`restoreChatDraft`, kein Löschen beim
  Einsetzen, Voranstellen bei Fehlschlag im unsichtbaren Kontext), die Chat-Auswahl folgt
  auch einem im Hintergrund fertig gewordenen Chat (N3), Fokus kehrt nach Abschluss in
  `#chatInput` zurück (N4), `forgetChatState`/`deleteChat` räumen Auswahl und Entwürfe auf
  (N2), D14 kommt ohne Timing aus (N5). Neue UI-Fälle U22–U24, U1 prüft den Fokus.
  Gates: `cargo fmt --check` sauber, `cargo test` (124 bestanden, 1 ignoriert),
  `npm run build` und `npm run test:ui` (30 bestanden) grün, `npm run tauri -- build`
  erfolgreich. Mutationsbelege im Bericht: `.herd/impl-1-korrekturen-2-bericht.md`.
  Kein Dev-Server oder Tauri-Prozess gestartet; `sudo dpkg -i youtube-summarizer.deb`
  steht weiterhin beim Maintainer aus.
- 2026-09-19: Video-Chat Korrekturpaket 1 (Reviews Grok/Gemini): chatSelection,
  Render-Zähler nur für den sichtbaren Chat, Status/Entwürfe/Input-Sperre, eigene
  CSS-Klassen (`chat-row…`), Listener-Rejection abgefangen, Abbruchprüfung vor dem
  Speichern (R1), camelCase im Automation-Body (R2), U15–U21 und verschärfte Tests.
  Bericht: `.herd/impl-1-korrekturen-bericht.md`.

- 2026-09-19: Video-Chat Etappe 1 komplett. Korrekturen an 1a (K1: `ChatTurnResult.messages`
  ist jetzt der vollständige Verlauf nach der Runde; K2: `request_id` aus reinem Whitespace
  wird abgelehnt, Tests `d13_second_turn_returns_the_full_history` und
  `k2_request_id_with_only_whitespace_is_invalid`). Etappe 1b: neuer Chat-Tab (`src/chat.ts`,
  Template/CSS/Typen/State, `renderMarkdownInto` in `summary-view.ts`, `detail.ts`-Hooks,
  `bindChatEvents`), UI-Mock um `chat_*` und Video 3 erweitert, `tests/ui/chat.test.mjs` mit
  U1–U14. Gates: `cargo fmt --check` sauber, `cargo test` (121 bestanden, 1 ignoriert),
  `npm run build` und `npm run test:ui` (20 bestanden) grün, `npm run tauri -- build`
  erfolgreich (deb/rpm/AppImage, Symlinks aktualisiert). Bericht:
  `.herd/impl-1b-bericht.md`. Installation per `sudo dpkg -i youtube-summarizer.deb` steht
  aus; kein Dev-Server oder Tauri-Prozess gestartet.
- 2026-09-19: Video-Chat Etappe 1a (Backend) umgesetzt: `chats`/`chat_messages`
  in `storage.rs` (inkl. `append_chat_turn` in einer Transaktion), Modelle
  (`Chat`, `ChatMessageRecord`, `NewChatMessage`, `ChatTurnResult`, Serde
  camelCase), neues Modul `src-tauri/src/chat.rs` (`build_chat_messages`,
  `chat_send_impl`, `ChatRuns`-Laufregister, Commands `chat_list`/`chat_messages`/
  `chat_delete`/`chat_send`/`chat_cancel`, Event `ai:chat_stream`) und die drei
  Automation-Endpunkte. Tests P1–P10 und D1–D12 in `src-tauri/src/chat/tests.rs`,
  Provider-Seite über einen lokalen Test-HTTP-Server. `cargo fmt` und `cargo test`
  (119 bestanden, 1 ignoriert) grün; Mutationsnachweis P4/P7 in einer Kopie unter
  `/tmp/yts-mut-1a` (beide rot, wenn der Verlauf nicht in `extra_parts` einfließt).
  Bericht: `.herd/impl-1a-bericht.md`. Etappe 1b (Frontend) und der Release-Build
  stehen noch aus; kein Dev-Server oder Tauri-Prozess gestartet.

- 2026-09-19: Windows-Befunde vom 2026-09-11 umgesetzt (auf Linux, unter Windows
  noch nicht gegengeprüft): UI-Harness sucht Chrome/Edge/Chromium pro Plattform
  (`CHROMIUM_PATH` hat Vorrang) und weicht bei belegtem Vite-Port aus, daher läuft
  `test:ui` wieder parallel ohne `--test-concurrency=1`; `.gitattributes` mit
  `* text=auto eol=lf` (Renormalisierung ohne Änderungen); `.lnk`-Shortcut ignoriert;
  Windows-Abschnitt in `AGENTS.md`. Abweichend vom Befund wird
  `src-tauri/gen/schemas/` nicht mehr versioniert statt `windows-schema.json`
  einzuchecken: Die Dateien erzeugt jeder Build neu, das Tauri-Template ignoriert
  sie ebenfalls. `npm run test:ui` dreimal in Folge grün (6 bestanden).
- 2026-09-19: Mermaid-Flowcharts zeigten leere Kästen: Mermaid legt Labels als
  HTML in `<foreignObject>` ab, das SVG-Profil von DOMPurify entfernt diese.
  Fix in `getMermaid()` (`src/summary-view.ts`): `htmlLabels: false` (native
  SVG-Texte) plus `flowchart.wrappingWidth: 320` gegen Umbruch mitten im Wort.
  Neuer Regressionstest `tests/ui/summary-mermaid.test.mjs` (vor Fix rot, nach
  Fix grün); `test:ui` läuft jetzt mit `--test-concurrency=1`, weil alle
  Testdateien denselben festen Vite-Port nutzen. `npm run build`,
  `npm run test:ui` (6 bestanden) und `npm run tauri -- build` grün; kein
  Rust-Code geändert, `cargo test` nicht erneut gelaufen. Installation per
  `sudo dpkg -i youtube-summarizer.deb` steht noch aus. Kein Dev-Server aktiv.
- 2026-09-11 (Windows 11): `origin/main` per Fast-Forward auf 80bd721 gezogen, `npm run build`,
  `npm run tauri -- build` (NSIS-Setup 5,4 MB und MSI 7,3 MB) und `cargo test` (92 bestanden,
  1 Netzwerktest ignoriert) grün. `npm run test:ui` nur mit
  `CHROMIUM_PATH` auf das lokale Chrome grün (5 bestanden), siehe Windows-TODOs. Kein Dev-Server aktiv.
- 2026-09-06: Etappe 3 umgesetzt (Reines Refactoring der Modulgrenzen ohne
  Verhaltensänderung). Backend: `migration.rs` für Alt-Konfig-Migration,
  `summarize.rs` für Zusammenfassungslogik und Tests aus `commands.rs`
  ausgelagert. Frontend: `main.ts` auf 140 Zeilen Bootstrap
  reduziert (vorher rund 2.150), Domänenlogik in `types.ts`, `utils.ts`, `template.ts`, `state.ts`,
  `summary-view.ts`, `summary-dialog.ts`, `detail.ts` und `library.ts` aufgeteilt.
  Kein Feature-Modul über 600 Zeilen, kein DOM-Zugriff auf Modulebene.
  `cargo fmt`, `cargo test` (94 bestanden, 1 Netzwerktest ignoriert),
  `npm run build` und `npm run test:ui` (5 bestanden) grün. Kein Dev-Server aktiv.
  Release-Build (`npm run tauri -- build`) danach erfolgreich, `.deb` über
  den Projekt-Symlink installierbar.
- 2026-09-06: Etappe 2 umgesetzt (`SummaryTarget` entkoppelt
  `summarize_video_impl` von den Konfigurationsspeichern, Setter in
  `AiConfigService`/`AuthStore` übernehmen erst nach erfolgreichem Save,
  Sammlungszuordnungen in einer Abfrage, schlanke Listenobjekte mit
  `has_transcript`/`has_summary`; `openSummaryDialog` hydriert schlanke Objekte
  nach). `cargo fmt`, `cargo test` (94 bestanden, 1 Netzwerktest ignoriert),
  `npm run build` und `npm run test:ui` (5 bestanden) grün. Kein Dev-Server aktiv.
- 2026-09-06: Etappe 1 umgesetzt (Race Conditions, Standardmodell-Validierung,
  Stream-Abschluss, UI-Testharness, gleiche Guards in deleteActiveVideo und
  updateActiveVideoCollections). `cargo fmt`, `cargo test` (87 bestanden, 1
  Netzwerktest ignoriert), `npm run build` und `npm run test:ui` (3 bestanden) grün.
  UI-Regressionstests vor Fix rot und nach Fix grün belegt. Kein Dev-Server aktiv.
- 2026-09-06: Code-Review dokumentiert in `docs/code-review-2026-09-06.md`;
  Abarbeitung oben erfasst. `npm run build` erfolgreich, `cargo test` mit
  80 bestandenen Tests und einem ignorierten Netzwerktest. Race Condition beim
  Videowechsel mit verzögerten Antworten reproduziert. Keine Implementierungsänderungen;
  im Review und bei der Dokumentation keinen Dev-Server oder Tauri-Prozess gestartet.
- Date: 2026-09-05 (transcript error visibility feature, spec: `docs/spec-transcript-error.md`)
- `cargo fmt`, `cargo test` (80 passed, 1 network test ignored) and
  `npm run build` green. Transcript load failures are stored in `videos.transcript_error`
  on add and refresh (when no transcript is present), cleared upon successful
  transcript update, and surfaced in the add status line, transcript tab (with VPN
  actionable hint on `LOGIN_REQUIRED`), and T-chip tooltip. No dev server or Tauri
  process left running.
- Previous: 2026-08-30 (video description feature + seek links + player sizing) —
  75 passed, 1 ignored; npm run build green.
- Older verified states were trimmed 2026-08-29; see the git history of this
  file if needed.
