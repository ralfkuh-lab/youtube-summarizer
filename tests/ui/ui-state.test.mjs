import test from "node:test";
import assert from "node:assert/strict";
import { withApp } from "./harness.mjs";

// UI-Zustand im Backend (ui-state.json) statt localStorage: Der Mock haelt ihn
// in sessionStorage, damit er ein page.reload() uebersteht wie die Datei.

const STORED_SUMMARY_SETTINGS = {
  detail: "short",
  lang: "german",
  useChapters: "no",
  presetId: "standard",
  modules: {
    tables: false,
    mermaid: true,
    assessment: false,
    verify: true,
    timestamps: false,
    links: false,
  },
};

const TOOL_CATALOG = {
  catalog: {
    openai: {
      id: "openai",
      name: "OpenAI",
      models: {
        "gpt-4o": { id: "gpt-4o", name: "GPT-4o", tool_call: true },
      },
    },
  },
  source: "cache",
  updatedAt: "2026-09-01T00:00:00Z",
};

const WEB_SEARCH_CONFIGURED = {
  webSearchConfig: { enabled: true, searxngUrl: "http://127.0.0.1:8080" },
};

async function openSummaryDialog(page, videoId) {
  await page.waitForSelector(`.video-item[data-id="${videoId}"]`);
  await page.locator(`.video-item[data-id="${videoId}"]`).click();
  await page.locator("#summarizeBtn").click();
  await page.waitForSelector("#summaryModal", { state: "visible", timeout: 5000 });
}

async function uiStateSetCalls(page) {
  return page.evaluate(() =>
    window.__tauriMock.calls
      .filter((call) => call.cmd === "ui_state_set")
      .map((call) => call.args),
  );
}

async function openChat(page, videoId) {
  await page.waitForSelector(`.video-item[data-id="${videoId}"]`);
  await page.locator(`.video-item[data-id="${videoId}"]`).click();
  await page.locator('.tab[data-tab="chat"]').click();
  await page.waitForSelector("#chatInput");
}

async function waitForChatReady(page, mock) {
  await page.waitForFunction(
    () => window.__tauriMock.calls.some((call) => call.cmd === "web_search_config_get"),
    undefined,
    { timeout: 5000 },
  );
  await mock.waitForPending();
}

test("S1: Der Zusammenfassen-Dialog zeigt beim ersten Öffnen die gespeicherten Werte, auch bei langsamem Laden", async () => {
  await withApp(
    async (page, mock) => {
      await openSummaryDialog(page, 2);
      await mock.waitForPending();

      assert.strictEqual(await page.locator("#summaryDetail").inputValue(), "short");
      assert.strictEqual(await page.locator("#summaryLang").inputValue(), "german");
      assert.strictEqual(await page.locator("#summaryUseChapters").inputValue(), "no");
      assert.strictEqual(await page.locator("#summaryModTables").isChecked(), false);
      assert.strictEqual(await page.locator("#summaryModMermaid").isChecked(), true);
      assert.strictEqual(await page.locator("#summaryModVerify").isChecked(), true);
      assert.deepStrictEqual(
        await uiStateSetCalls(page),
        [],
        "Öffnen allein darf nichts speichern",
      );
    },
    {
      fixtures: { uiState: { summarySettings: STORED_SUMMARY_SETTINGS } },
      delays: { ui_state_get: 400 },
    },
  );
});

test("S2: Zusammenfassen speichert nur summarySettings und lässt die Chat-Werte stehen", async () => {
  await withApp(
    async (page, mock) => {
      await openSummaryDialog(page, 2);
      await mock.waitForPending();
      await page.selectOption("#summaryDetail", "detailed");
      await page.locator("#summaryModLinks").check();
      await page.locator("#summaryStart").click();
      await page.waitForFunction(
        () => window.__tauriMock.calls.some((call) => call.cmd === "ui_state_set"),
        undefined,
        { timeout: 5000 },
      );
      await mock.waitForPending();

      const calls = await uiStateSetCalls(page);
      assert.strictEqual(calls.length, 1);
      assert.strictEqual(calls[0].key, "summarySettings");
      assert.strictEqual(calls[0].value.detail, "detailed");
      assert.strictEqual(calls[0].value.lang, "german", "unveränderte Werte bleiben erhalten");
      assert.strictEqual(calls[0].value.modules.links, true);

      const stored = await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("ui_state_get"));
      assert.strictEqual(stored.chatModel, "kept", "chatModel darf nicht überschrieben werden");
      assert.strictEqual(stored.chatWebSearch, true);

      await page.reload();
      await openSummaryDialog(page, 2);
      await mock.waitForPending();
      assert.strictEqual(await page.locator("#summaryDetail").inputValue(), "detailed");
      assert.strictEqual(await page.locator("#summaryModLinks").isChecked(), true);
    },
    {
      fixtures: {
        uiState: {
          summarySettings: STORED_SUMMARY_SETTINGS,
          chatModel: "kept",
          chatWebSearch: true,
        },
      },
    },
  );
});

test("S3: Der Websuche-Schalter im Chat übersteht einen Neustart", async () => {
  await withApp(
    async (page, mock) => {
      await openChat(page, 2);
      await waitForChatReady(page, mock);
      assert.strictEqual(await page.locator("#chatWebSearch").isChecked(), false);
      await page.locator("#chatWebSearch").check();
      await mock.waitForPending();

      const calls = await uiStateSetCalls(page);
      assert.deepStrictEqual(calls, [{ key: "chatWebSearch", value: true }]);

      await page.reload();
      await openChat(page, 2);
      await waitForChatReady(page, mock);
      assert.strictEqual(await page.locator("#chatWebSearch").isChecked(), true);
    },
    { fixtures: { catalog: TOOL_CATALOG, ...WEB_SEARCH_CONFIGURED } },
  );
});
