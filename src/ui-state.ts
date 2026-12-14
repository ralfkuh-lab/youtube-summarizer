import { invoke } from "@tauri-apps/api/core";

/// Geraetelokaler UI-Zustand, gespeichert vom Backend in `ui-state.json`
/// (Commands `ui_state_get` / `ui_state_set`). Frueher lag er im
/// `localStorage`; der aendert sich aber mit dem Port des lokalen
/// Frontend-Servers, der bei jedem Start neu gewaehlt wird.
export type UiState = {
  summarySettings?: unknown;
  chatModel?: string;
  chatWebSearch?: boolean;
};

export type UiStateKey = keyof UiState;

let cache: UiState = {};
let loaded = false;
let loading: Promise<UiState> | null = null;

/// Laedt den Zustand einmal pro Seitenaufruf; weitere Aufrufe teilen sich das
/// Ergebnis. Fehler ergeben den leeren Zustand (die Aufrufer setzen dann ihre
/// Defaults) und werden beim naechsten Aufruf erneut versucht.
export function loadUiState(): Promise<UiState> {
  if (loaded) return Promise.resolve(cache);
  loading ??= invoke<UiState>("ui_state_get")
    .then((state) => {
      // Werte, die waehrend des Ladens schon gesetzt wurden, sind neuer.
      cache = { ...(state ?? {}), ...cache };
      loaded = true;
      return cache;
    })
    .catch((error) => {
      console.error("UI-Zustand konnte nicht geladen werden", error);
      loading = null;
      return cache;
    });
  return loading;
}

/// Synchroner Blick in den Cache; vor dem ersten Laden ist er leer.
export function getUiState(): UiState {
  return cache;
}

/// Setzt genau einen Schluessel. Der Cache folgt sofort, das Backend aendert
/// nur diesen Schluessel, die anderen bleiben unberuehrt.
export async function setUiState<K extends UiStateKey>(key: K, value: UiState[K]): Promise<void> {
  cache = { ...cache, [key]: value };
  try {
    await invoke("ui_state_set", { key, value: value ?? null });
  } catch (error) {
    console.error(`UI-Zustand '${key}' konnte nicht gespeichert werden`, error);
  }
}
