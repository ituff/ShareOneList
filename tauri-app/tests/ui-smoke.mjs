// Exercises the compiled Rust/Wasm interface with an in-memory Tauri fixture.
// No desktop session, cloud credentials, network drive or model key is needed.
import { chromium } from "playwright-core";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
const dist = fileURLToPath(new URL("../dist", import.meta.url));

// Exercise the same player script that the desktop app injects into the iframe.
async function checkRecordingProgress(page, btn, see) {
  const playerUrl = "https://fixture.sharepoint.com/preview";
  await page.route(playerUrl, (route) =>
    route.fulfill({ contentType: "text/html", body: "<body>Player</body>" }),
  );
  await page.getByText("Recording.mp4", { exact: true }).dblclick();
  await page.frameLocator("iframe[data-player]").getByText("Player").waitFor();
  const player = page.frame({ url: playerUrl });
  await player.evaluate(() => {
    const manifest = `<MPD><Period duration="PT4S"><AdaptationSet>
      <Representation id="1"><SegmentTemplate media="part-$Number$" duration="1"/>
      </Representation></AdaptationSet></Period></MPD>`;
    window.partRequests = [];
    const parts = new Promise((resolve) => (window.finishParts = resolve));
    const save = new Promise((resolve) => (window.finishSave = resolve));
    window.fetch = async (url, init) => {
      if (url.endsWith("/videomanifest")) {
        if (init?.signal) {
          window.downloadSignal = init.signal;
          await new Promise((resolve, reject) => {
            window.finishManifest = resolve;
            init.signal.addEventListener("abort", () => reject(init.signal.reason));
          });
        }
        return new Response(manifest);
      }
      if (url.includes("/upload?")) {
        window.saved = await init.body.text();
        await save;
        return new Response();
      }
      const part = url.split("part-")[1];
      window.partRequests.push(part);
      if (Number(part) > 2) await parts;
      return new Response(part);
    };
  });
  await player.addScriptTag({
    path: fileURLToPath(new URL("../src-tauri/src/stream_boot.js", import.meta.url)),
  });
  await player.evaluate(() => fetch(location.origin + "/videomanifest"));
  const start = btn("Save recording (stream capture)");
  await start.click();
  const bar = page.getByRole("progressbar");
  await see("Fetching manifest…");
  assert.equal(await bar.getAttribute("aria-valuenow"), null);
  await player.evaluate(() => finishManifest());
  await see("50%");
  await see("2 / 4");
  assert.equal(await bar.getAttribute("aria-valuenow"), "50");
  assert.equal(await bar.locator("div").evaluate((el) => el.style.width), "50%");
  // A player manifest refresh must not take ownership of the running download.
  await player.evaluate(() => fetch(location.origin + "/videomanifest"));
  await player.evaluate(() => finishParts());
  await see("Saving recording…");
  assert.ok(await btn("Cancel").isDisabled());
  assert.equal(await bar.getAttribute("aria-valuenow"), null);
  await player.waitForFunction(() => window.saved);
  assert.equal(await player.evaluate(() => window.saved), "1234");
  assert.deepEqual(await player.evaluate(() => partRequests), ["1", "2", "3", "4"]);
  await player.evaluate(() => finishSave());
  await see("Recording saved");
  await bar.waitFor({ state: "hidden" });

  await start.click();
  await see("Fetching manifest…");
  await player.evaluate(() => fetch(location.origin + "/videomanifest"));
  await btn("Cancel").click();
  await player.waitForFunction(() => downloadSignal.aborted);
  await bar.waitFor({ state: "hidden" });
}

const server = http.createServer((req, res) => {
  const pathname = new URL(req.url, "http://localhost").pathname;
  const file = pathname === "/" ? "index.html" : path.basename(pathname);
  if (
    !/^[\w.-]+\.(html|css|js|wasm|png|svg)$/.test(file) ||
    !fs.existsSync(path.join(dist, file))
  ) {
    res.writeHead(404).end();
    return;
  }
  const ext = path.extname(file);
  res.setHeader(
    "Content-Type",
    {
      ".js": "text/javascript",
      ".html": "text/html",
      ".css": "text/css",
      ".wasm": "application/wasm",
      ".svg": "image/svg+xml",
      ".png": "image/png",
    }[ext],
  );
  res.end(fs.readFileSync(path.join(dist, file)));
});
server.listen(0, "127.0.0.1", async () => {
  let browser, page;
  const errors = [];
  try {
    const channel =
      process.env.SOL_BROWSER ||
      (process.platform === "win32" ? "msedge" : "chrome");
    browser = await chromium.launch({ channel, headless: true });
    page = await browser.newPage({ viewport: { width: 1120, height: 760 } });
    page.setDefaultTimeout(12000);
    page.on("pageerror", (e) => {
      console.error("PAGEERROR", e);
      errors.push(e.message);
    });
    page.on("console", (msg) => {
      if (msg.type() === "error" && !msg.text().includes("404"))
        console.error("CONSOLE", msg.text().slice(0, 400));
    });
    await page.addInitScript(() => {
      let listeners = {};
      window.calls = [];
      const config = {
        language: "en-US",
        theme: "light",
        updateChannel: "stable",
        closeToTray: false,
        window: { width: 1120, height: 760 },
        segmentDownloadConcurrency: 4,
        autoBackupItems: [],
      };
      const items = [
        {
          id: "a",
          name: "Accounts",
          isFolder: true,
          lastModified: "2025-02-17T12:00:00Z",
        },
        {
          id: "b",
          name: "Notes.md",
          isFolder: false,
          size: 1450,
          lastModified: "2025-02-17T12:00:00Z",
          webUrl: "https://example.org/notes",
        },
      ];
      const accounts = [
        {
          homeAccountId: "u",
          cloudType: "global",
          accountType: "organization",
          driveId: "d",
          displayName: "Demo User",
        },
        {
          homeAccountId: "p",
          cloudType: "global",
          accountType: "personal",
          driveId: "f",
          displayName: "Personal User",
        },
        {
          homeAccountId: "c",
          cloudType: "china",
          accountType: "organization",
          driveId: "g",
          displayName: "China User",
        },
      ];
      window.emit = (name, payload) => listeners[name]?.({ payload });
      window.__TAURI__ = {
        event: {
          listen: async (name, f) => {
            listeners[name] = f;
            return () => {};
          },
        },
        core: {
          invoke: async (cmd, args) => {
            calls.push({ cmd, args });
            if (cmd === "plugin:path|join") return args.paths.join("/");
            if (cmd === "plugin:dialog|open")
              return args.options.directory ? "/demo" : ["/demo/upload.txt"];
            if (cmd === "plugin:dialog|save") return args.options.defaultPath;
            if (cmd === "resume_download" && !window.retried) {
              window.retried = true;
              throw { type: "Auth", message: "Session no longer valid" };
            }
            if (cmd === "login")
              return {
                cloudEnv: "global",
                homeAccountId: "u",
                driveId: "d",
                displayName: "Demo User",
              };
            if (cmd === "llm_chat") {
              const send = (kind, delta) =>
                emit("llm-chat-event", {
                  requestId: args.requestId,
                  kind,
                  delta,
                });
              setTimeout(() => {
                send("reasoning", "reason");
                send("delta", "Received ");
                send("delta", "**answer**");
                send("done");
              }, 35);
              return { usedMemories: ["Example memory"] };
            }
            return (
              {
                get_config: config,
                get_accounts: accounts,
                get_llm_config: {
                  config: {
                    providers: [
                      {
                        id: "one",
                        name: "Demo",
                        hasApiKey: true,
                        models: [{ modelId: "gpt:1", displayName: "Example" }],
                      },
                    ],
                    defaultModel: { providerId: "one", modelId: "gpt:1" },
                    memory: { enabled: true, extractEvery: 5 },
                  },
                },
                get_download_tasks: [],
                "plugin:path|resolve_directory": "/demo",
                "plugin:path|dirname": "/demo",
                upload_files: ["upload-1"],
                download_file: { batchId: "download-1", batchName: "Notes.md" },
                get_drive_quota: { used: 4096, total: 16384, remaining: 12288 },
                list_files: args.itemId === "root"
                  ? [...items, { id: "video", name: "Recording.mp4", isFolder: false }]
                  : [],
                get_preview_url: "https://fixture.sharepoint.com/preview",
                probe_download_allowed: true,
                begin_stream_download: { port: 12345, uploadToken: "fixture" },
                search_files: items,
                get_text_content: "**Demo text** <script>alert(1)</script>",
                get_meeting_recordings: [],
                get_sharepoint_sites: [
                  { id: "site", displayName: "Example Site" },
                ],
                get_site_drives: [{ id: "lib", name: "Reports" }],
                catalog_query: [],
                chat_list_conversations: [],
                chat_new_conversation: "new",
                chat_open_conversation: { id: "old", messages: [] },
                webdav_status: { running: true, port: 1426, mounts: [] },
                webdav_diagnose: { platform: "linux" },
                memory_list: [],
                catalog_status: [],
                get_backup_password_state: {},
                check_update: null,
              }[cmd] ?? null
            );
          },
        },
      };
    });
    await page.goto("http://127.0.0.1:" + server.address().port + "/");
    const btn = (name) =>
      page.getByRole("button", { name, exact: true }).first();
    const see = (name) =>
      page
        .getByText(name, { exact: true })
        .filter({ visible: true })
        .first()
        .waitFor({ state: "visible" });
    const nav = (name) =>
      page
        .locator("aside nav")
        .getByRole("button", { name, exact: true })
        .click();
    const check = async (name) => {
      const state = await page.evaluate(() => ({
        text: document.body.innerText,
        missing: [...document.querySelectorAll("use")]
          .map((x) => x.getAttribute("href"))
          .filter((h) => !h?.includes("#")),
      }));
      let bad = state.text.match(
        /\b(?:home|files|nav|settings|llm|memory|backup|tasks|tools|webdavMount|sitemap|search|accounts)\.\w+|\{\{\w+\}\}/g,
      );
      assert.deepEqual(state.missing, [], name + " has malformed icons");
      if (bad?.some((k) => k !== "llm.json")) errors.push(name + ":" + bad);
      console.log("ok", name);
    };
    await see("Search files");
    await check("home");
    await page.locator("input").first().fill("Notes");
    await page.locator("input").first().press("Enter");
    await see("Notes.md");
    await check("search");
    await nav("Files");
    await see("Demo User");
    await page.getByText("Personal User", { exact: true }).dblclick();
    await see("OneDrive");
    assert.equal(
      await page.getByText("SharePoint", { exact: true }).count(),
      0,
    );
    await btn("Back").click();
    await page.getByText("Demo User", { exact: true }).dblclick();
    await see("SharePoint");
    await check("hub");
    await page.getByText("SharePoint", { exact: true }).click();
    await btn("Example Site").click();
    await btn("Reports").click();
    await see("Notes.md");
    await check("list");
    await btn("New Folder").click();
    await page.locator(".overlay input").fill("Example folder");
    await btn("Confirm").click();
    await page.waitForFunction(() =>
      calls.some((c) => c.cmd === "create_folder"),
    );
    const folder = await page.evaluate(
      () => calls.find((c) => c.cmd === "create_folder").args,
    );
    assert.equal(folder.driveId, "lib");
    assert.equal(folder.parentId, "root");
    assert.equal(folder.name, "Example folder");
    await page
      .getByText("Notes.md", { exact: true })
      .click({ button: "right" });
    await btn("Delete").click();
    await btn("Cancel").click();
    assert.equal(
      await page.evaluate(() => calls.some((c) => c.cmd === "delete_item")),
      false,
    );
    await btn("Upload files").click();
    await page.waitForFunction(() =>
      calls.some((c) => c.cmd === "upload_files"),
    );
    const uploaded = await page.evaluate(
      () => calls.find((c) => c.cmd === "upload_files").args,
    );
    assert.deepEqual(uploaded.filePaths, ["/demo/upload.txt"]);
    assert.equal(uploaded.driveId, "lib");
    await btn("Selection Mode").click();
    await page.getByText("Notes.md", { exact: true }).click();
    await page.getByRole("button", { name: /Download Selected/ }).click();
    await page.waitForFunction(() =>
      calls.some((c) => c.cmd === "download_file"),
    );
    const download = await page.evaluate(
      () => calls.find((c) => c.cmd === "download_file").args,
    );
    assert.equal(download.itemId, "b");
    assert.equal(download.driveId, "lib");
    assert.equal(download.homeAccountId, "u");
    assert.equal(download.localPath, "/demo/Notes.md");
    await btn("Selection Mode").click();
    await check("file operations");
    await page.getByText("Accounts", { exact: true }).click();
    await see("This folder is empty");
    await btn("Back").click();
    await see("Notes.md");
    await page
      .getByText("Notes.md", { exact: true })
      .click({ button: "right" });
    await page
      .locator(".fixed")
      .getByText(/Bookmark/i)
      .first()
      .click();
    await nav("Bookmarks");
    await see("Notes.md");
    await nav("Files");
    await page.getByText("Notes.md", { exact: true }).dblclick();
    await see("Demo text");
    await check("preview");
    await btn("Back").click();
    await checkRecordingProgress(page, btn, see);
    await check("recording progress");
    await nav("Task Manager");
    await see("upload.txt");
    await page.evaluate(() =>
      emit("progress-event", {
        taskId: "42",
        fileName: "Download.bin",
        status: "downloading",
        transferredBytes: 42,
        totalBytes: 100,
      }),
    );
    await see("Download.bin");
    await check("tasks");
    await page.evaluate(() =>
      emit("progress-event", {
        taskId: "42",
        fileName: "Download.bin",
        cloudEnv: "global",
        status: "paused",
        transferredBytes: 42,
        totalBytes: 100,
      }),
    );
    await btn("Resume").click();
    await see("Sign in again");
    await btn("Sign in").click();
    await page.waitForFunction(
      () => calls.filter((c) => c.cmd === "resume_download").length === 2,
    );
    await page.waitForSelector(".overlay", { state: "hidden" });
    if (process.env.SOL_TASK_SCREENSHOT) {
      await page.setViewportSize({ width: 1120, height: 1300 });
    }
    const statusColors = {
      completed: "rgb(22, 163, 74)",
      failed: "rgb(220, 38, 38)",
      downloading: "rgb(37, 99, 235)",
      uploading: "rgb(37, 99, 235)",
      paused: "rgb(202, 138, 4)",
      queued: "rgb(202, 138, 4)",
      cancelled: null,
    };
    await page.evaluate((statuses) => {
      for (const status of statuses) {
        emit("progress-event", {
          taskId: `color-${status}`,
          fileName: `Color ${status}`,
          status,
          transferredBytes: status === "completed" ? 100 : 60,
          totalBytes: 100,
        });
      }
    }, Object.keys(statusColors));
    for (const dark of [false, true]) {
      await page.evaluate((dark) => document.documentElement.classList.toggle("dark", dark), dark);
      for (const [status, expected] of Object.entries(statusColors)) {
        const row = page.locator("article").filter({ hasText: `Color ${status}` });
        const bar = row.locator(".h-1\\.5 > div");
        await bar.waitFor();
        assert.equal(await bar.evaluate((el) => el.style.width), status === "completed" ? "100%" : "60%", status);
        const color = expected ?? (dark ? "rgb(148, 163, 184)" : "rgb(100, 116, 139)");
        await bar.evaluate((el, color) => new Promise((resolve, reject) => {
          const deadline = Date.now() + 2000;
          const check = () => {
            if (getComputedStyle(el).backgroundColor === color) resolve();
            else if (Date.now() >= deadline) reject(new Error(`Expected ${color}, got ${getComputedStyle(el).backgroundColor}`));
            else requestAnimationFrame(check);
          };
          check();
        }), color);
      }
      if (process.env.SOL_TASK_SCREENSHOT) {
        await page.screenshot({ path: `${process.env.SOL_TASK_SCREENSHOT}-${dark ? "dark" : "light"}.png`, fullPage: true });
      }
    }
    await page.evaluate(() => document.documentElement.classList.remove("dark"));
    if (process.env.SOL_TASK_SCREENSHOT) {
      await page.setViewportSize({ width: 1120, height: 760 });
    }
    console.log("ok task progress colors");
    await nav("Tools");
    await check("tools");
    await nav("Settings");
    await check("appearance");
    for (const key of [
      "General",
      "Downloads",
      "AI Assistant",
      "Backup",
      "Mounting",
      "About",
    ]) {
      await page.locator("main nav").getByText(key, { exact: true }).click();
      await check(key);
      if (key === "Mounting") {
        await btn("New mount").click();
        await page.locator("main select").nth(1).selectOption("site");
        await page.waitForFunction(() =>
          document.body.innerText.includes("Reports"),
        );
      }
    }
    await nav("Home");
    await page.locator("main input").first().fill("Hello");
    await page.locator("main input").first().press("Shift+Enter");
    await see("answer");
    await check("chat");
    const call = await page.evaluate(() =>
      calls.find((c) => c.cmd === "llm_chat"),
    );
    assert.equal(call.args.modelId, "gpt:1");
    assert.equal(call.args.contextFiles.length, 6);
    await btn("All accounts").click();
    await page.getByText("Select all accounts", { exact: true }).click();
    const count = await page.evaluate(
      () =>
        calls.filter(
          (c) => c.cmd === "search_files" || c.cmd === "catalog_query",
        ).length,
    );
    await page.locator("textarea").fill("no context");
    await page.locator("textarea").press("Enter");
    await page.waitForFunction(
      () => calls.filter((c) => c.cmd === "llm_chat").length === 2,
    );
    assert.equal(
      await page.evaluate(
        () =>
          calls.filter(
            (c) => c.cmd === "search_files" || c.cmd === "catalog_query",
          ).length,
      ),
      count,
    );
    await nav("Settings");
    await page.getByText("Appearance & Language", { exact: true }).click();
    await page.locator("main select").first().selectOption("zh-CN");
    await page.waitForSelector("html[lang=zh-CN]");
    for (const lang of ["de-DE", "ja-JP", "zh-CN"]) {
      await page.locator("main select").first().selectOption(lang);
      await page.waitForFunction(
        (lang) => document.documentElement.lang === lang,
        lang,
      );
      await check(lang);
    }
    await page.evaluate(() => emit("close-guard-requested", null));
    await page.locator(".overlay").waitFor();
    await check("guard");
    assert.deepEqual(errors, []);
    console.log(
      "PASS",
      await page.evaluate(() => [...new Set(calls.map((c) => c.cmd))].length),
      "unique commands",
    );
  } catch (e) {
    console.error(e.message);
    if (page) {
      console.log((await page.locator("body").innerText()).slice(-900));
    }
    process.exitCode = 1;
  } finally {
    await browser?.close();
    server.close();
  }
});
