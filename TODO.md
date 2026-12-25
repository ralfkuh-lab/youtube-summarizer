# Working Notes

This is the shared working file for project state, TODOs and handoff notes between sessions.

## Project Goal

Build a cross-platform desktop app for Linux, Windows and macOS that can collect YouTube videos, load transcripts and create AI summaries.

## Current State

The app is the Tauri 2 implementation (TypeScript frontend, Rust backend);
the old Python implementation is long gone. Feature history lives in the git
log and in `docs/` (specs). Highlights of what is shipped: video library with
collections/search/filters, Innertube transcript loading, AI provider/model
configuration ported from folio, live-streaming summaries, and the extended
summarize dialog (prompt presets + modules, summary history, Mermaid,
clickable timestamps, prompt-injection hardening) — spec:
`docs/spec-summary-dialog.md`. Since 2026-08-30 the video description is
stored (`videos.description`, from the watch HTML's player response), shown
as a collapsible block under the detail title and passed to the summarizer
as an untrusted DESCRIPTION prompt block. Timestamps in the description are
seek links into the video tab, and the video player sizes itself against
the actual panel space via container queries (cqw/cqh; the grid rows are
explicitly assigned because the hidden codec notice creates no grid item).
The transcript button is always visible ("Neu laden" once a transcript
exists) so old videos can backfill chapters and description. A "links"
module in the summarize dialog asks the model for a 'Ressourcen' section
built from helpful description links (opt-in, persisted like the other
modules). Since 2026-09-05 transcript fetch failures are persisted per video
in `videos.transcript_error` and displayed across the UI (status message on add,
dedicated error card with VPN guidance on `LOGIN_REQUIRED` in the transcript
tab, and detail tooltip on the 'T' status chip) — spec:
`docs/spec-transcript-error.md`. Shipped and verified by the maintainer:
multi-device sync (`docs/spec-sync.md`, server
`https://yt-sync.srv1280390.hstgr.cloud`) and the local-agent handoff
(`docs/spec-agent-handoff.md`).

- 2026-12-14: Frontend server port is picked freely at every start (Windows had reserved the former fixed port 14220, the window stayed blank); UI settings (`summarySettings`, `chatModel`, `chatWebSearch`) moved from `localStorage` to `ui-state.json` in the backend. Release build installed on Windows (NSIS); a YouTube playback check on the installed build is still pending.

## Next TODOs

- Video-Chat ([Spec](docs/spec-video-chat.md)) — umgesetzt und reviewt; seit 2026-10-09 werden Tool-Ergebnisse früherer Runden beim Senden auf 2 000 Zeichen gekürzt (Delimiter bleiben geschlossen), und Modelle gelten als tool-fähig, außer der Katalog sagt `tool_call: false`. Offen:
  - [ ] Manuell in der installierten App prüfen: Live-Streaming, Tool-Aktivität während der Anfrage, „Stopp“, Video-/Chatwechsel während einer Anfrage (bisher nur per UI-Tests mit Mock und per Automation-API belegt).
- [ ] Oberfläche (2026-10-09: SVG-Icons statt Emoji, einheitliche Leerzustände, Fokus-/Hover-/Busy-Stile) in der installierten App unter WebKitGTK ansehen.
- macOS: erster Build und Start nach [docs/release.md](docs/release.md) (dort die ungeprüften Punkte bestätigen).
- UI-Tests: Seit 2026-10-11 läuft der Vite-Server im Harness ohne File-Watching (`watch: null`). Vorher hat der parallele Lauf das Inotify-Limit erschöpft (ENOSPC durch `src-tauri/target`); seitdem ist der Parallel-Lauf 156/156 grün. Treten die früheren 30-s-Start-Timeouts („504 Outdated Optimize Dep“) wieder auf, `optimizeDeps.include` prüfen.
- Ideen:
  - Import/Export, mehrere Videos auf einmal zusammenfassen, Metadaten/Transkripte gesammelt neu laden (pro Video gibt es „Neu laden“).
  - Transkript-Ausweichwege: Übersetzung via `tlang` für `isTranslatable`-Spuren; weitere Innertube-Clients (WEB, TV_EMBEDDED) oder yt-dlp, wenn der ANDROID-Client keine Untertitel liefert.
  - Fehlerkarte im Zusammenfassungs-/Chat-Tab (Fehler stehen bisher nur in der Statuszeile).
  - Abhaken des Standardmodells lässt `defaultModel` stehen (Statuszeile zeigt es weiter) – entscheiden, ob es zurückgesetzt werden soll.
  - Niedrige Priorität: Playlist-URL-Import (öffentlich/nicht gelistet), später ggf. YouTube-OAuth.

## Known Notes

- The automation API is only available in debug builds and prints its URL as `AUTOMATION_URL=http://127.0.0.1:<port>/api`. The frontend server prints `FRONTEND_URL=http://localhost:<port>/index.html`; in `npm run tauri dev` the window loads that URL too and the plugin serves `dist/` from disk (not Vite), so run `npm run build` to see frontend changes.
- The ignored Rust test `fetches_transcript_from_innertube_caption_url` uses live YouTube network access.
- Node >= 20 is required for development/builds; the installed app does not need Node.
- The app is installed as a deb package (`sudo dpkg -i youtube-summarizer.deb`), see AGENTS.md.

## Last Verified State

Nur der letzte Stand; ältere Einträge stehen in [docs/verification-log.md](docs/verification-log.md).

- 2026-12-24: Videos mit deaktiviertem Einbetten (oEmbed 401) lassen sich hinzufügen; der Titel kommt dann aus der Watch-Seite. Nach Rebase auf f36a165: `cargo test` 407 bestanden/5 ignoriert, `npm run build`, `npm run test:ui` 163/163, Netztest `adds_video_with_embedding_disabled` (inkl. Transkript) grün. Am 2026-12-25 Release-Build aus 568c962 unter Linux installiert; Frontend-Server startet dort (HTTP 200), YouTube-Wiedergabe nicht geprüft. Kein Dev-Server aktiv.
