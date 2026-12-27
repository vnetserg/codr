import { test, expect } from "@playwright/test";
import { spawn, spawnSync, execFileSync } from "node:child_process";
import { once } from "node:events";
import {
  chmodSync,
  copyFileSync,
  renameSync,
  readFileSync,
  writeFileSync,
  mkdtempSync,
  mkdirSync,
  existsSync,
  readdirSync,
} from "node:fs";
import { resolve, join } from "node:path";
import { randomUUID } from "node:crypto";

const nixPackage = process.env.CODR_TEST_PACKAGE;
const serverPath = nixPackage ? resolve(nixPackage, "bin/codr") : resolve("target/release/server");
const bridgePath = "./bridge.sh";
const hookCommand = JSON.parse(readFileSync("practice/.codex/hooks.json")).hooks.UserPromptSubmit[0]
  .hooks[0].command;
const owner = "simulated-thread",
  url = "http://localhost:14317";
let dir, server, launchUrl;
const env = { ...process.env, CODR_PORT: "14317", CODEX_THREAD_ID: owner };
function cliFor(thread, ...args) {
  const output = execFileSync("../bridge.sh", args, {
    cwd: join(dir, "practice"),
    env: { ...env, CODEX_THREAD_ID: thread },
  });
  return JSON.parse(output);
}
const cli = (...args) => cliFor(owner, ...args);
const launch = () => cli("launch").handle;
function hook(prompt, turn_id = randomUUID(), session_id = owner) {
  const cwd = join(dir, "practice");
  const input = { hook_event_name: "UserPromptSubmit", session_id, turn_id, prompt, cwd };
  const text = execFileSync("/bin/sh", ["-c", hookCommand], {
    cwd,
    env,
    input: JSON.stringify(input),
  }).toString();
  if (!text) return null;
  expect(text).not.toContain("private-marker");
  const out = JSON.parse(text).hookSpecificOutput;
  expect(out.hookEventName).toBe("UserPromptSubmit");
  return JSON.parse(out.additionalContext.match(/^Codr (\{.*\}) /)[1]);
}
const design = readFileSync("examples/design.md", "utf8");
const coding = readFileSync("examples/rust.md", "utf8");
function snap(turn, prompt = "dictated reply") {
  const { snapshot } = hook(prompt, turn);
  const path = join(dir, ".codr/snapshots", snapshot.snapshot_id);
  const read = (name) => readFileSync(join(path, name), "utf8");
  expect(JSON.parse(read("meta.json"))).toEqual(snapshot);
  return {
    ...snapshot,
    code: read("code.txt"),
    summary: JSON.parse(read("summary.json")),
    scene: JSON.parse(read("scene.excalidraw")),
    png: join(path, "board.png"),
  };
}
async function boot() {
  server = spawn(serverPath, [], {
    cwd: dir,
    // The Nix launcher must supply the entire playground toolchain itself.
    env: { ...env, TMPDIR: dir, PATH: nixPackage ? "" : env.PATH },
    stdio: ["ignore", "pipe", "inherit"],
  });
  const [line] = await Promise.race([
    once(server.stdout, "data"),
    once(server, "exit").then(() => {
      throw Error("Server failed to start");
    }),
  ]);
  launchUrl = line.toString().trim().split(/\s+/).at(-1);
  expect(new URL(launchUrl).origin).toBe(url);
  expect(new URL(launchUrl).searchParams.get("token")).toBeTruthy();
}
async function stop() {
  if (server?.exitCode === null && !server.signalCode) {
    server.kill();
    await once(server, "exit");
  }
}
let external, errors;
test.beforeEach(async ({ page }) => {
  mkdirSync("target", { recursive: true });
  dir = mkdtempSync(resolve("target/interview test "));
  execFileSync("git", ["init", "-q"], { cwd: dir });
  mkdirSync(join(dir, "practice"));
  copyFileSync(bridgePath, join(dir, bridgePath));
  if (!nixPackage) {
    mkdirSync(join(dir, "target/release"), { recursive: true });
    copyFileSync("target/release/bridge", join(dir, "target/release/bridge"));
  }
  external = [];
  errors = [];
  page.on("pageerror", (e) => {
    errors.push(e.message);
    console.error(e.message);
  });
  page.on("console", (m) => {
    if (m.type() === "error") {
      errors.push(m.text().slice(0, 250));
      console.error(m.text().slice(0, 250));
    }
  });
  page.on("request", (r) => {
    if (/^https?:/.test(r.url()) && !r.url().startsWith(url + "/")) external.push(r.url());
  });
  await boot();
  if (nixPackage) expect(existsSync(join(dir, "target"))).toBe(false);
  await page.goto(launchUrl);
  expect(new URL(page.url()).search).toBe("");
  await ready(page);
});
test.afterEach(async () => {
  await stop();
  expect(external).toEqual([]);
  expect(errors).toEqual([]);
});
async function ready(page) {
  await expect(page.getByText("Connected", { exact: true })).toBeVisible({ timeout: 12000 });
  expect(cli("doctor").editor_ready).toBe(true);
}
const button = (page, name) => page.getByRole("button", { name, exact: true });
const editor = (page) => page.locator("#code .cm-content");
const savedWork = () => JSON.parse(readFileSync(join(dir, ".codr/work.json"), "utf8")).document.work;
async function type(page, text) {
  await editor(page).click();
  await page.keyboard.press("Escape");
  await page.keyboard.press("A");
  await page.keyboard.insertText(text);
  await page.keyboard.press("Escape");
}
async function arrow(page, label) {
  const canvas = page.locator("#board canvas.excalidraw__canvas.interactive");
  const box = await canvas.boundingBox();
  const x = box.x + box.width * 0.36,
    y = box.y + box.height * 0.52;
  await page.mouse.click(x, y);
  await page.keyboard.press("a");
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 180, y - 45, { steps: 10 });
  await page.mouse.up();
  await page.mouse.dblclick(x + 90, y - 23);
  await page.locator("#board textarea").last().waitFor();
  await page.keyboard.insertText(label);
  await page.keyboard.press("Escape");
}
test("login redirects to a stable root and the session expires on restart", async ({
  page,
  browser,
  request,
}) => {
  const firstUrl = launchUrl;
  const workspace = url + "/";
  expect(page.url()).toBe(workspace);
  const exchange = await page.request.get(firstUrl, { maxRedirects: 0 });
  expect(exchange.status()).toBe(303);
  expect(exchange.headers()["referrer-policy"]).toBe("no-referrer");
  expect(exchange.headers()["cache-control"]).toBe("no-store");
  expect(exchange.headers().location).toBe("/");
  const session = (await page.context().cookies(workspace)).find((c) => c.name.startsWith("codr_"));
  expect(session).toMatchObject({
    name: "codr_14317",
    domain: new URL(url).hostname,
    httpOnly: true,
    sameSite: "Strict",
    path: "/",
  });
  expect(session.value).not.toBe(new URL(firstUrl).searchParams.get("token"));
  const cookie = { Cookie: `${session.name}=${session.value}` };
  expect((await page.request.get(workspace, { maxRedirects: 0 })).status()).toBe(200);
  expect((await page.request.get(workspace + "?token=wrong")).status()).toBe(401);
  await page.reload();
  await ready(page);
  const reader = await browser.newPage();
  try {
    for (const address of [workspace, workspace + "?token=wrong", workspace + "index.html"]) {
      expect((await reader.goto(address)).status()).toBe(401);
      await expect(reader.locator("body")).toContainText("requires authentication");
      await expect(reader.locator("#main")).toHaveCount(0);
    }
    expect(await reader.context().cookies()).toEqual([]);
    expect((await request.get(workspace + "web_bg.wasm")).status()).toBe(401);
    await expect(page.locator(".status")).toHaveText("Connected");

    await page.goto("about:blank");
    await expect.poll(() => cli("doctor").editor_ready).toBe(false);
    await reader.goto(firstUrl);
    await ready(reader);
    await stop();
    await boot();
    await expect(reader.getByRole("alert")).toContainText("Session expired");
    await expect(button(reader, "Run")).toBeDisabled();
  } finally {
    await reader.close();
  }
  expect(launchUrl === firstUrl).toBe(false);
  expect((await request.get(firstUrl)).status()).toBe(401);
  expect((await request.get(workspace, { headers: cookie })).status()).toBe(401);
  expect(cli("doctor").editor_ready).toBe(false);
  await page.goto(launchUrl);
  await ready(page);
  expect(page.url()).toBe(workspace);
  expect((await request.get(workspace, { headers: cookie })).status()).toBe(401);
  const sessions = (await page.context().cookies(workspace)).filter((c) => c.name === session.name);
  expect(sessions).toHaveLength(1);
  expect(sessions[0].value).not.toBe(session.value);
  await page.reload();
  await ready(page);
});

test("the original loopback address still works with its own login", async ({ page }) => {
  const numeric = new URL(launchUrl);
  numeric.hostname = "127.0.0.1";
  const workspace = numeric.origin + "/";
  expect((await page.request.get(workspace)).status()).toBe(401);
  await page.goto("about:blank");
  await expect.poll(() => cli("doctor").editor_ready).toBe(false);
  const other = await page.context().newPage();
  await other.goto(numeric.href);
  await ready(other);
  expect(other.url()).toBe(workspace);
  expect((await other.request.get(workspace, { headers: { Origin: url } })).status()).toBe(403);
  await other.close();
});

test("the server rejects direct unauthenticated WebSocket upgrades before any commands", async ({
  page,
  request,
}) => {
  const socket = page.url() + "ws";
  await page.goto("about:blank");
  await expect.poll(() => cli("doctor").editor_ready).toBe(false);
  const headers = {
    Connection: "Upgrade",
    Upgrade: "websocket",
    "Sec-WebSocket-Version": "13",
    "Sec-WebSocket-Key": Buffer.alloc(16).toString("base64"),
    Origin: url,
  };
  for (const address of [socket, socket + "?token=wrong", socket + new URL(launchUrl).search]) {
    expect((await request.get(address, { headers })).status()).toBe(401);
  }
  const forged = { ...headers, Cookie: "codr_14317=invalid" };
  expect((await request.get(socket, { headers: forged })).status()).toBe(401);
  const foreign = { ...headers, Origin: "https://another.invalid" };
  expect((await page.request.get(socket, { headers: foreign })).status()).toBe(403);
  expect(cli("doctor").editor_ready).toBe(false);
});

test("the hook ignores opening prompts until CLI start, then snapshots them", async () => {
  const prompt = design + "\nprivate-marker";
  expect(hook(prompt)).toBeNull();
  const handle = launch();
  expect(hook(prompt)).toBeNull();
  const { session } = cli("start", handle, "60").clock;
  expect(snap(randomUUID(), prompt).clock.session).toEqual(session);
});

test("practice hook and CLI share root state with a read-only legacy inbox", async () => {
  const legacy = join(dir, ".codr/inbox");
  mkdirSync(legacy, { recursive: true });
  chmodSync(legacy, 0o500);
  try {
    const handle = launch();
    expect(handle).toBeTruthy();
    const { session } = cli("start", handle, "60").clock;
    expect(snap().clock.session).toEqual(session);
    const root = JSON.parse(execFileSync(bridgePath, ["doctor"], { cwd: dir, env }));
    expect(root.clock.session).toEqual(session);
  } finally {
    chmodSync(legacy, 0o700);
  }
});

test("bridge launcher prefers the running package and ignores invalid or stale hints", async () => {
  const cargo = join(dir, "target/release/bridge");
  const hint = join(dir, ".codr/bridge-path");
  const wrong = join(dir, "wrong-bridge");
  if (nixPackage) {
    mkdirSync(join(dir, "target/release"), { recursive: true });
    writeFileSync(cargo, "#!/bin/sh\nexit 42\n", { mode: 0o755 });
    expect(cli("doctor").editor_ready).toBe(true);
    renameSync(cargo, wrong);
  } else {
    writeFileSync(wrong, "#!/bin/sh\nexit 42\n", { mode: 0o755 });
    writeFileSync(hint, wrong + "\n");
    expect(cli("doctor").editor_ready).toBe(true);
  }

  mkdirSync(join(dir, "result/bin"), { recursive: true });
  const result = join(dir, "result/bin/codr-bridge");
  if (nixPackage) copyFileSync(resolve(nixPackage, "bin/codr-bridge"), result);
  else renameSync(cargo, result);
  writeFileSync(hint, `/nix/store/${"0".repeat(32)}-codr-0.0.0/bin/codr-bridge\n`);
  expect(cli("doctor").editor_ready).toBe(true);
  expect(launch()).toBeTruthy();
});

test("both live panes, exact text, thread isolation, restart and duplicates", async ({
  page,
  context,
}) => {
  expect(cli("doctor").clock.state).toBe("idle");
  expect(hook("Discuss Start mock interview")).toBeNull();
  const h = launch();
  const first = cli("start", h, "120").clock.session;
  expect(cli("start", h, "60").clock.session).toEqual(first);
  expect(hook("private-marker", randomUUID(), "other")).toBeNull();
  await page.screenshot({ path: "target/desk.png" });
  const tab = await context.newPage();
  await tab.goto(page.url());
  await expect(tab.getByText(/another tab/i)).toBeVisible();
  expect(await tab.locator(".cm-editor").count()).toBe(0);
  await tab.close();
  await arrow(page, "private-marker");
  await button(page, "Code").click();
  const code = "fn main() { /* private-marker */ }  \n\n";
  await type(page, code);
  const t = randomUUID(),
    a = snap(t);
  expect(a.freshness).toBe("fresh");
  expect(a.clock.session).toEqual(first);
  expect(a.code).toBe(code);
  expect(a.summary.some((e) => e.type === "arrow")).toBe(true);
  expect(a.summary.some((e) => e.text === "private-marker")).toBe(true);
  expect(a.has_png).toBe(true);
  expect(snap(t).snapshot_id).toBe(a.snapshot_id);
  await page.screenshot({ path: "target/code.png" });
  await button(page, "Board").click();
  const b = snap();
  expect(b.code).toBe(code);
  expect(b.last_saved.rev).toEqual(a.last_saved.rev);
  expect(readFileSync(b.png)).toEqual(readFileSync(a.png));
  await page.reload();
  await ready(page);
  await stop();
  await expect(page.locator(".status")).toContainText("Offline");
  await boot();
  await page.goto(launchUrl);
  await ready(page);
  const c = snap();
  expect(c.code).toBe(code);
  expect(c.clock.session).toEqual(first);
  expect(c.summary.find((e) => e.type === "text").text).toBe("private-marker");
});

test("Nord keeps both carets legible and preserves the saved board colors", async ({ page }) => {
  const night = "rgb(46, 52, 64)";
  const snow = "rgb(236, 239, 244)";
  const frost = "rgb(136, 192, 208)";
  const block = page.locator("#code .cm-fat-cursor");
  const caret = page.locator("#code .cm-cursor-primary.cm-cursor");
  await type(page, 'fn main() {\n    let message = "hello";\n}');
  await page.keyboard.type("gg0");
  await expect(block).toHaveText("f");
  await expect(block.locator("..")).toHaveCSS("animation-duration", "0s");
  await expect(block).toHaveCSS("background-color", snow);
  await expect(block).toHaveCSS("color", night);
  await expect(editor(page).getByText("main", { exact: true })).toHaveCSS("color", frost);
  await expect(page.locator("#code .cm-editor")).toHaveCSS("background-color", night);
  await page.keyboard.press("i");
  await expect(caret).toHaveCSS("border-left-color", snow);
  await expect(caret.locator("..")).toHaveCSS("animation-duration", "0s");
  await page.keyboard.press("Escape");
  await button(page, "Set timer").click();
  await expect(block).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
  await expect(block).toHaveCSS("outline-color", frost);
  await expect(page.locator("#solo-panel")).toHaveCSS("background-color", "rgb(59, 66, 82)");
  await page.keyboard.press("Escape");
  await page.getByRole("switch", { name: "Vim" }).click();
  await expect(caret).toHaveCSS("border-left-color", snow);
  await expect(caret.locator("..")).toHaveCSS("animation-duration", "0s");
  await expect(page.locator("#board .excalidraw.theme--dark").first()).toBeVisible();
  cli("start", launch(), "90");
  await arrow(page, "worker");
  expect(snap().scene.appState.viewBackgroundColor).toBe("#ffffff");
});

test("Rust operators render as separate characters in source and output", async ({ page }) => {
  await type(page, `fn main() {
    match 42 {
        n if n == 42 => println!("n == 42 => true"),
        _ => unreachable!(),
    }
}`);
  await button(page, "Run").click();
  const stdout = page.locator(".transcript pre");
  await expect(stdout).toHaveText("n == 42 => true", { timeout: 15000 });
  await page.evaluate(() => document.fonts.ready);
  for (const line of [editor(page).locator(".cm-line").nth(2), stdout]) {
    // Compare the rendered glyphs, since ligatures leave the text itself unchanged.
    const actual = await line.screenshot();
    const separate = await line.screenshot({
      style: '* { font-feature-settings: "calt" 0, "liga" 0, "clig" 0 !important }',
    });
    expect(actual.equals(separate), line.toString()).toBe(true);
  }
});

test("autosave keeps the connected header quiet", async ({ page }) => {
  await type(page, "autosaved");
  await expect.poll(() => savedWork().code).toBe("autosaved");
  await expect(page.locator(".status")).toHaveText("Connected");
  await expect(page.locator("header .save")).toHaveCount(0);
  await expect(page.locator("header")).not.toContainText(/Saved|Saving/);
});

test("Cmd+S and Ctrl+S do nothing across the workspace", async ({ page }) => {
  const canvas = page.locator("#board canvas.interactive");
  for (const target of [editor(page), canvas, button(page, "Split")]) {
    const canceled = await target.evaluate((node) => {
      let reachedTarget = false;
      const onKey = () => {
        reachedTarget = true;
      };
      node.addEventListener("keydown", onKey, true);
      const blocked = ["metaKey", "ctrlKey"].map((modifier) => {
        const event = new KeyboardEvent("keydown", {
          key: "s",
          code: "KeyS",
          [modifier]: true,
          bubbles: true,
          cancelable: true,
        });
        node.dispatchEvent(event);
        return event.defaultPrevented && !reachedTarget;
      });
      node.removeEventListener("keydown", onKey, true);
      return blocked;
    });
    expect(canceled).toEqual([true, true]);
  }
  await editor(page).click();
  await page.keyboard.press("i");
  await page.keyboard.type("s");
  await page.keyboard.press("Meta+s");
  await page.keyboard.press("Control+s");
  await page.keyboard.type("t");
  await expect(editor(page)).toHaveText("st");
});

test("Vim editing and undo history survive resizing, background ticks and focus changes", async ({
  page,
}) => {
  cli("start", launch(), "90");
  await editor(page).click();
  const kb = page.keyboard;
  const mode = page.locator(".mode");
  await kb.press("i");
  await expect(mode).toHaveText("insert");
  await kb.type("alpha beta gamma");
  await kb.press("Escape");
  await expect(mode).toHaveText("normal");
  await kb.type("0w");
  await kb.press("v");
  await expect(mode).toHaveText("visual");
  await kb.type("ed");
  expect(snap().code).toBe("alpha  gamma");
  await kb.press("u");
  expect(snap().code).toBe("alpha beta gamma");
  await kb.press("Control+r");
  expect(snap().code).toBe("alpha  gamma");
  await kb.press("u");
  await kb.type("/gamma");
  await kb.press("Enter");
  await kb.type("dw");
  const after = snap();
  expect(after.code).toBe("alpha beta ");
  expect(after.summary).toEqual([]);
  const divider = page.getByRole("separator", { name: "Resize panels" });
  const rect = await divider.boundingBox();
  await page.mouse.move(rect.x + 4, rect.y + 50);
  await page.mouse.down();
  await page.mouse.move(rect.x - 120, rect.y + 50, { steps: 10 });
  await page.mouse.up();
  expect((await divider.boundingBox()).x).toBeLessThan(rect.x - 80);
  const original = await editor(page).elementHandle();
  const cdp = await page.context().newCDPSession(page);
  async function keyboardListeners() {
    const totals = [];
    for (const expression of ["window", "document", "document.querySelector('#code .cm-content')"]) {
      const { result } = await cdp.send("Runtime.evaluate", { expression });
      const { listeners } = await cdp.send("DOMDebugger.getEventListeners", {
        objectId: result.objectId,
      });
      totals.push(listeners.filter((e) => e.type.startsWith("key")).length);
    }
    return totals;
  }
  const listeners = await keyboardListeners();
  for (let i = 0; i < 4; i++) for (const p of ["Code", "Board", "Split"]) await button(page, p).click();
  expect(await original.evaluate((e) => e.isConnected)).toBe(true);
  expect(await keyboardListeners()).toEqual(listeners);
  await expect(editor(page)).toHaveCount(1);
  await expect(page.locator("#board canvas.interactive")).toHaveCount(1);
  await arrow(page, "channel");
  expect(snap().code).toBe("alpha beta ");
  await editor(page).click();
  await kb.press("u");
  expect(snap().code).toBe("alpha beta gamma");
  await page.getByRole("switch", { name: "Vim" }).click();
  await kb.type("v");
  expect(snap().code).toContain("v");
  await page.getByLabel("Language", { exact: true }).selectOption("text");
  expect(snap().language).toBe("text");
  await page.getByRole("switch", { name: "Vim" }).click();
  await expect(mode).toHaveText("normal");
});

for (const vim of [true, false]) {
  test(`Rust pairs, lifetime syntax and four-space blocks with Vim ${vim ? "on" : "off"}`, async ({
    page,
  }) => {
    cli("start", launch(), "90");
    const kb = page.keyboard;
    await editor(page).click();
    if (vim) await kb.press("i");
    else await page.getByRole("switch", { name: "Vim" }).click();

    const signature = "fn pick<'a>(s: &'a str) {";
    await kb.type(signature);
    expect(snap().code).toBe(signature + "}");
    await kb.press("Enter");
    expect(snap().code).toBe(signature + "\n    \n}");
    await kb.type("if ready {");
    await kb.press("Enter");
    await kb.type("print!(");
    await kb.type("[");
    expect(snap().code).toContain("        print!([])");
    await kb.press("Backspace");
    expect(snap().code).toContain("        print!()");
    await kb.type('"');
    expect(snap().code).toContain('        print!("")');
    await kb.type('ok");');
    const expected = signature + '\n    if ready {\n        print!("ok");\n    }\n}';
    expect(snap().code).toBe(expected);
    await kb.press("Tab");
    expect(snap().code).toContain("            print!");
    await kb.press("Shift+Tab");
    expect(snap().code).toBe(expected);
    if (vim) {
      await kb.press("Escape");
      await kb.type(">>");
      expect(snap().code).toContain("            print!");
      await kb.type("u{");
      expect(snap().code).toBe(expected);
    }
  });
}

test("folds, indentation guides and occurrence highlights preserve the captured source", async ({
  page,
}) => {
  cli("start", launch(), "90");
  const code = "fn main() {\n    if ready {\n        run(ready);\n    }\n}";
  await type(page, code);
  const original = snap();
  const guides = editor(page).locator(".cm-indent-markers");
  await expect(guides.first()).toBeVisible();
  expect(
    await guides.first().evaluate((el) => getComputedStyle(el, "::before").backgroundImage),
  ).toContain("gradient");
  const open = page.getByTitle("Fold line", { exact: true });
  await expect(open).toHaveCount(2);
  await open.first().click();
  await expect(editor(page)).not.toContainText("run(ready)");
  expect(snap().code).toBe(code);
  await page.getByTitle("Unfold line", { exact: true }).filter({ visible: true }).first().click();
  await expect(editor(page)).toContainText("run(ready)");
  await editor(page).focus();
  await page.keyboard.type("ggj^wve");
  await expect(editor(page).locator(".cm-selectionMatch")).toHaveText("ready");
  expect(snap().last_saved.rev).toEqual(original.last_saved.rev);
  await page.screenshot({ path: "target/editor.png" });
  // Vim reserves plain brackets for movement. Use the leader for wrapping.
  await page.keyboard.type("\\(");
  expect(snap().code).toBe(code.replace("if ready", "if (ready)"));
  await expect(page.locator(".mode")).toHaveText("normal");
  await page.keyboard.press("u");
  expect(snap().code).toBe(code);
});

test("language changes keep one buffer, with plain text and no completion UI", async ({ page }) => {
  cli("start", launch(), "90");
  const kb = page.keyboard;
  const change = async (name) => {
    await page.getByLabel("Language", { exact: true }).selectOption(name);
    await editor(page).focus();
  };
  await page.getByRole("switch", { name: "Vim" }).click();
  await expect(page.locator(".filebar select option")).toHaveText(["Rust", "Plain text"]);
  await kb.type("fn main() {");
  await kb.press("Enter");
  await kb.type("ret");
  await kb.press("Control+Space");
  await expect(page.locator(".cm-tooltip-autocomplete")).toHaveCount(0);
  await change("text");
  await expect(button(page, "Run")).toHaveCount(0);
  await expect(button(page, "Format")).toHaveCount(0);
  expect(snap().code).toBe("fn main() {\n    ret\n}");
  await kb.press("ControlOrMeta+a");
  await kb.press("Backspace");
  await kb.press("Tab");
  await kb.type('(["');
  expect(snap().code).toBe('  (["');
  await change("rust");
  await kb.press("ControlOrMeta+a");
  await kb.type("value");
  await kb.press("ControlOrMeta+a");
  await kb.type("[");
  expect(snap().code).toBe("[value]");
});

test("legacy buffers reopen as plain text with no execution controls", async ({ page }) => {
  await page.goto("about:blank");
  await stop();
  const file = join(dir, ".codr/work.json");
  const saved = JSON.parse(readFileSync(file, "utf8"));
  const code = "package main\n\nfunc main() {\n\tprintln(42)\n}\n";
  Object.assign(saved.document.work, { code, language: "go" });
  writeFileSync(file, JSON.stringify(saved));
  await boot();
  await page.goto(launchUrl);
  await ready(page);
  await expect(page.getByLabel("Language", { exact: true })).toHaveValue("text");
  await expect(button(page, "Run")).toHaveCount(0);
  cli("start", launch(), "60");
  const recovered = snap();
  expect(recovered.language).toBe("text");
  expect(recovered.code).toBe(code);
});

test("Format runs rustfmt only on demand and is one undoable edit", async ({ page }) => {
  const raw = 'fn main(){let x=42;println!("{x}");}';
  const formatted = 'fn main() {\n    let x = 42;\n    println!("{x}");\n}\n';
  const saved = () => savedWork().code;
  await type(page, raw);
  await expect.poll(saved).toBe(raw);
  await button(page, "Run").click();
  const output = page.getByRole("region", { name: "Rust output" });
  await expect(output).toContainText("Success", { timeout: 15000 });
  await expect(output).toContainText("42");
  expect(saved()).toBe(raw);
  await button(page, "Format").click();
  await expect.poll(saved).toBe(formatted);
  await expect(output).toContainText("Source changed");
  await expect(output).toContainText("42");
  await expect(editor(page)).toBeFocused();
  await expect(page.locator("#code .cm-fat-cursor")).toHaveText("}");
  await page.screenshot({ path: "target/rust-format.png" });
  await button(page, "Format").click();
  await expect(editor(page)).toBeFocused();
  await page.keyboard.press("u");
  await expect.poll(saved).toBe(raw);
  await page.keyboard.press("Control+r");
  await expect.poll(saved).toBe(formatted);
  await page.reload();
  await ready(page);
  cli("start", launch(), "90");
  expect(snap().code).toBe(formatted);
  for (const width of [1080, 960, 820, 740, 610]) {
    await page.setViewportSize({ width, height: 720 });
    expect(await page.locator(".filebar").evaluate((bar) => bar.scrollWidth <= bar.clientWidth)).toBe(
      true,
    );
    await expect(button(page, "Format")).toBeInViewport();
  }
});

test("Format reports parse errors and cannot overwrite a newer edit", async ({ page }) => {
  const output = page.getByRole("region", { name: "Rust output" });
  const format = button(page, "Format");
  await page.getByRole("switch", { name: "Vim" }).click();
  await page.keyboard.insertText("fn main(){");
  await format.click();
  await expect(output).toContainText("Format error");
  await expect(output).toContainText("unclosed delimiter");
  await expect(editor(page)).toHaveText("fn main(){");
  await editor(page).focus();
  await page.keyboard.insertText("}");
  // Dispatch both changes in one turn, before even a fast formatter can reply.
  await format.evaluate((button) => {
    button.click();
    document.querySelector("#code .cm-content").focus();
    document.execCommand("insertText", false, " // newer");
  });
  await expect(output).toContainText("Skipped");
  await expect(editor(page)).toHaveText("fn main(){} // newer");
  await format.click();
  await expect(editor(page)).toHaveText("fn main() {} // newer");
  await page.keyboard.press("ControlOrMeta+z");
  await expect(editor(page)).toHaveText("fn main(){} // newer");
});

test("Rust playground runs the current buffer, reports errors and keeps output local", async ({
  page,
}) => {
  const output = page.getByRole("region", { name: "Rust output" });
  const kb = page.keyboard;
  const code = 'fn main() {\n    println!("result = {}", 6 * 7);\n    eprintln!("diagnostic");\n}';
  await type(page, code);
  await kb.press("ControlOrMeta+Enter");
  await expect(output).toContainText("Success", { timeout: 15000 });
  await expect(output).toContainText("result = 42");
  await expect(output).toContainText("diagnostic");
  await expect(page.locator(".mode")).toHaveText("normal");
  await page.screenshot({ path: "target/rust-run.png" });
  cli("start", launch(), "60");
  expect(snap().code).toBe(code);
  await page.getByRole("switch", { name: "Vim" }).click();
  await kb.press("ControlOrMeta+a");
  await kb.insertText('fn main() { let n: u32 = "no"; }');
  await expect(output).toContainText("Source changed");
  await button(page, "Run").click();
  await expect(output).toContainText("Compile error");
  await expect(output).toContainText("main.rs:1:");
  await expect(output).toContainText("mismatched types");
  await expect(output).not.toContainText("result = 42");
  await page.screenshot({ path: "target/rust-error.png" });
  await output.getByRole("button", { name: "main.rs:1:26" }).click();
  await expect(editor(page)).toBeFocused();
  await expect(page.locator(".codefoot")).toContainText("Col 26");
  await kb.type("a");
  await expect(output.getByRole("button", { name: "main.rs:1:26" })).toHaveCount(0);
  await button(page, "Close output").click();
  await expect(output).toBeHidden();
});

test("Rust playground can compile without main, test, and stop while the workspace stays live", async ({
  page,
}) => {
  const output = page.getByRole("region", { name: "Rust output" });
  await type(page, "pub fn answer() -> u8 { 42 }\n#[test] fn check() { assert_eq!(answer(), 42); }");
  await button(page, "More Rust actions").click();
  await page.screenshot({ path: "target/rust-actions.png" });
  await button(page, "Compile").click();
  await expect(output).toContainText("Success", { timeout: 15000 });
  await expect(output).not.toContainText("1 passed");
  await button(page, "More Rust actions").click();
  await button(page, "Test").click();
  await expect(output).toContainText("1 passed", { timeout: 15000 });
  cli("start", launch(), "90");
  const code =
    'fn main() { println!("waiting"); std::thread::sleep(std::time::Duration::from_secs(60)); }';
  await page.getByRole("switch", { name: "Vim" }).click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText(code);
  await page.keyboard.press("Control+Enter");
  await expect(output).toContainText("waiting", { timeout: 15000 });
  const during = snap();
  expect(during.freshness).toBe("fresh");
  expect(during.code).toBe(code);
  await button(page, "Stop").click();
  await expect(output).toContainText("Stopped");
  await expect(button(page, "Run")).toBeEnabled();
});

test("tab reload and server shutdown clean up Rust runs without replaying them", async ({ page }) => {
  const output = page.getByRole("region", { name: "Rust output" });
  const launchRun = async () => {
    await button(page, "Run").click();
    const stream = output.locator("pre");
    await expect.poll(() => stream.textContent(), { timeout: 15000 }).toMatch(/codr-\w+\n$/);
    const dir = (await stream.textContent()).trim();
    expect(existsSync(join(dir, "main.rs"))).toBe(true);
    return dir;
  };
  await type(
    page,
    'fn main() { println!("{}", std::env::current_dir().unwrap().display()); std::thread::sleep(std::time::Duration::from_secs(3)); }',
  );
  const first = await launchRun();
  await page.reload();
  await ready(page);
  await expect.poll(() => existsSync(first)).toBe(false);
  await expect(output).toHaveCount(0);
  const second = await launchRun();
  expect(second).not.toBe(first);
  await stop();
  await expect(output).toContainText("Connection lost");
  await expect(button(page, "Run")).toBeDisabled();
  await expect.poll(() => existsSync(second)).toBe(false);
  await boot();
  await page.goto(launchUrl);
  await ready(page);
  await expect(button(page, "Run")).toBeEnabled();
  await expect(output).toHaveCount(0);
});

async function delayExport(page, ms) {
  await page.evaluate((delay) => {
    const original = HTMLCanvasElement.prototype.toBlob;
    HTMLCanvasElement.prototype.toBlob = function (cb, ...rest) {
      HTMLCanvasElement.prototype.toBlob = original;
      return original.call(this, (blob) => setTimeout(() => cb(blob), delay), ...rest);
    };
  }, ms);
}

test("late export, blank board and stale snapshot on disconnect", async ({ page }) => {
  cli("start", launch(), "100");
  await arrow(page, "old");
  await delayExport(page, 5300);
  const old = snap();
  expect(old.freshness).toBe("timeout");
  expect(old.has_png).toBe(false);
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");
  const blank = snap();
  expect(blank.summary).toEqual([]);
  expect(blank.scene.elements).toEqual([]);
  expect(blank.freshness).toBe("fresh");
  expect(blank.has_png).toBe(true);
  expect(readFileSync(blank.png).readUInt32BE(16)).toBe(480);
  await page.waitForTimeout(1500);
  expect(readFileSync(snap().png)).toEqual(readFileSync(blank.png));
  expect(existsSync(old.png)).toBe(false);
  await type(page, "saved");
  const latest = snap();
  await page.close();
  await expect.poll(() => cli("doctor").editor_ready).toBe(false);
  const stale = snap();
  expect(stale.freshness).toBe("disconnected");
  expect(stale.last_saved).toEqual(latest.last_saved);
  expect(stale.code).toBe("saved");
});

test("expiry mid-capture, silent zero, later feedback, new prompt and owner", async ({ page }) => {
  await arrow(page, "start");
  await delayExport(page, 1400);
  const { id } = cli("start", launch(), "1").clock.session;
  const before = snap();
  expect(before.submitted_state).toBe("running");
  expect(before.clock.state).toBe("expired");
  expect(before.clock.remaining_ms).toBe(0);
  await expect(page.getByRole("timer")).toHaveText("Time’s up");
  const idle = cli("doctor");
  await page.waitForTimeout(650);
  expect(cli("doctor").last_capture).toEqual(idle.last_capture);
  await type(page, "after zero");
  await button(page, "Board").click();
  await arrow(page, "extra");
  const wrap = snap(randomUUID(), "Please give me feedback now");
  expect(wrap.submitted_state).toBe("expired");
  expect(wrap.code).toBe("after zero");
  expect(wrap.summary.some((e) => e.text === "extra")).toBe(true);
  expect(cli("finish", id).closed_now).toBe(true);
  expect(cli("finish", id).closed_now).toBe(false);
  await button(page, "Split").click();
  await type(page, " revised");
  await arrow(page, "final");
  await expect.poll(() => savedWork().scene.elements.some((e) => e.text === "final")).toBe(true);
  await page.reload();
  await ready(page);
  const later = snap(randomUUID(), "Any more feedback?");
  expect(later.submitted_state).toBe("closed");
  expect(later.code).toBe("after zero revised");
  expect(later.summary.some((e) => e.text === "final")).toBe(true);
  expect(later.clock.remaining_ms).toBe(0);
  expect(hook(coding, randomUUID(), "second")).toBeNull();
  const handle = cliFor("second", "launch").handle;
  const second = cliFor("second", "start", handle, "60").clock.session;
  expect(second.id).not.toBe(id);
  expect(hook("unrelated")).toBeNull();
  const fresh = hook("reply", randomUUID(), "second").snapshot;
  expect(fresh.clock.session).toEqual(second);
  expect(fresh.last_saved.rev).toEqual(later.last_saved.rev);
});

test("offline reload recovers unsynced text and skill fallback uses real thread environment", async ({
  page,
}) => {
  const h = cli("launch").handle;
  cli("start", h, "60");
  await stop();
  await expect(page.locator(".status")).toHaveText("Offline");
  await type(page, "edit offline");
  await expect(page.locator(".status")).toContainText("Unsynced");
  await boot();
  await page.goto(launchUrl);
  await ready(page);
  const snapshot = cli("snapshot").snapshot;
  expect(readFileSync(join(dir, ".codr/snapshots", snapshot.snapshot_id, "code.txt"), "utf8")).toBe(
    "edit offline",
  );
  expect(snapshot.freshness).toBe("fresh");
});

test("capture bypasses pending saves and isolates edits made during PNG rendering", async ({
  page,
}) => {
  cli("start", launch(), "90");
  // Hold back ordinary saves only. Capture must serialize the live widgets itself.
  await page.evaluate(() => {
    const send = WebSocket.prototype.send;
    WebSocket.prototype.send = function (data) {
      if (!JSON.parse(data).Save) send.call(this, data);
    };
    window.releaseSaves = () => {
      WebSocket.prototype.send = send;
    };
  });
  const initial = cli("doctor").last_saved;
  await type(page, "let a = 1;\n");
  await button(page, "Board").click();
  await arrow(page, "live");
  expect(cli("doctor").last_saved).toEqual(initial);
  const a = snap();
  expect(a.code).toBe("let a = 1;\n");
  expect(a.summary.some((e) => e.text === "live")).toBe(true);
  await page.evaluate(() => window.releaseSaves());
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");
  await arrow(page, "frozen");
  await delayExport(page, 1300);
  const child = spawn(bridgePath, ["snapshot"], { cwd: dir, env });
  let response = "";
  child.stdout.on("data", (data) => (response += data));
  const exit = once(child, "exit");
  await expect.poll(() => savedWork().scene.elements.some((e) => e.text === "frozen")).toBe(true);
  await page.waitForTimeout(140);
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");
  await button(page, "Code").click();
  await type(page, "new");
  await exit;
  const { snapshot } = JSON.parse(response);
  expect(snapshot.freshness).toBe("fresh");
  const path = join(dir, ".codr/snapshots", snapshot.snapshot_id);
  expect(readFileSync(join(path, "code.txt"), "utf8")).toBe(a.code);
  expect(JSON.parse(readFileSync(join(path, "summary.json"))).some((e) => e.text === "frozen")).toBe(
    true,
  );
  const next = snap();
  expect(next.code).toContain("new");
  expect(next.summary).toEqual([]);
  expect(next.last_saved.rev.board).toBeGreaterThan(snapshot.last_saved.rev.board);
});

test("rejects foreign origin, unknown thread, and keeps Vim focused past zero", async ({
  page,
  request,
}) => {
  expect(
    (await request.get(url + "/ws", { headers: { Origin: "https://another.invalid" } })).status(),
  ).toBe(403);
  expect((await page.request.get(page.url() + ".codr/work.json")).status()).toBe(404);
  await page.setViewportSize({ width: 1152, height: 720 });
  await editor(page).click();
  await page.keyboard.press("i");
  await page.keyboard.type("focus");
  cli("start", launch(), "1");
  await expect(page.getByRole("timer")).toHaveText("Time’s up");
  expect(cli("doctor").last_capture).toBeNull();
  await expect(page.locator(".mode")).toHaveText("insert");
  await expect(editor(page)).toBeFocused();
  await page.keyboard.type(" retained");
  await page.screenshot({ path: "target/expiry.png" });
  const expired = snap();
  expect(expired.code).toBe("focus retained");
  expect(expired.submitted_state).toBe("expired");
  const child = spawn(bridgePath, ["snapshot"], {
    cwd: dir,
    env: { ...env, CODEX_THREAD_ID: "unknown" },
  });
  let error = "";
  child.stdout.on("data", (chunk) => (error += chunk));
  await once(child, "exit");
  expect(JSON.parse(error).error).toBe("wrong_thread");
});

test("unfinished label and offscreen arrow are included without a blur", async ({ page }) => {
  cli("start", launch(), "90");
  await button(page, "Board").click();
  await arrow(page, "far");
  const kb = page.keyboard;
  await kb.press("Space");
  await kb.down("Space");
  await page.mouse.move(1100, 400);
  await page.mouse.down();
  await page.mouse.move(70, 400, { steps: 10 });
  await page.mouse.up();
  await kb.up("Space");
  await page.mouse.dblclick(850, 420);
  await page.locator("#board textarea").last().waitFor();
  await kb.insertText("live draft");
  const a = snap();
  expect(a.summary.some((e) => e.text === "live draft")).toBe(true);
  expect(a.summary.some((e) => e.text === "far")).toBe(true);
  expect(readFileSync(a.png).readUInt32BE(16)).toBeGreaterThan(1800);
  await expect(page.locator("#board textarea").last()).toBeFocused();
});

test("solo timer supports presets, pause across restart, reset and custom expiry without a chat", async ({
  page,
}) => {
  const timer = page.getByRole("timer");
  const setup = button(page, "Set timer");
  const start = button(page, "Start timer");
  const minutes = page.getByRole("spinbutton", { name: "Minutes" });
  const seconds = page.getByRole("spinbutton", { name: "Seconds" });
  await page.setViewportSize({ width: 1152, height: 720 });
  await type(page, "preserved");
  await setup.click();
  await button(page, "15 min").click();
  await expect(minutes).toHaveValue("15");
  await page.screenshot({ path: "target/solo-setup.png" });
  await start.click();
  await expect(timer).toHaveText(/^(15:00|14:59)$/);
  await button(page, "Pause timer").click();
  await expect(button(page, "Resume timer")).toBeVisible();
  const frozen = cli("doctor").clock;
  expect(frozen.state).toBe("paused");
  expect(frozen.session).toBeNull();
  expect(frozen.practice.duration_seconds).toBe(900);
  expect(hook("unrelated")).toBeNull();
  await page.screenshot({ path: "target/solo-paused.png" });
  await stop();
  await expect(button(page, "Resume timer")).toBeDisabled();
  await expect(button(page, "Reset timer")).toBeDisabled();
  await boot();
  await page.goto(launchUrl);
  await ready(page);
  await expect(button(page, "Resume timer")).toBeVisible();
  await page.waitForTimeout(1100);
  expect(cli("doctor").clock.remaining_ms).toBe(frozen.remaining_ms);
  await button(page, "Resume timer").click();
  await expect(button(page, "Pause timer")).toBeVisible();
  await expect.poll(() => cli("doctor").clock.remaining_ms).toBeLessThan(frozen.remaining_ms);
  await button(page, "Reset timer").click();
  await setup.click();
  await minutes.fill("0");
  await seconds.fill("0");
  await expect(start).toBeDisabled();
  await seconds.fill("1");
  await start.click();
  await expect(timer).toHaveText("Time’s up");
  await button(page, "Restart timer").click();
  await expect(timer).toHaveText("00:01");
  await button(page, "Reset timer").click();
  await expect(setup).toBeVisible();
  expect(cli("doctor").clock.state).toBe("idle");
  await expect(editor(page)).toHaveText("preserved");
});

test("Codex timer can be paused, resumed and reset from either side", async ({ page }) => {
  await type(page, "preserved");
  await button(page, "Set timer").click();
  const session = cli("start", launch(), "90").clock.session;
  const pause = button(page, "Pause timer");
  const resume = button(page, "Resume timer");
  await expect(pause).toBeVisible();
  await page.screenshot({ path: "target/codex-timer.png" });
  await expect(button(page, "Start timer")).not.toBeVisible();
  await pause.click();
  await expect(resume).toBeVisible();
  const frozen = cli("doctor").clock;
  expect(frozen.state).toBe("paused");
  expect(snap().submitted_state).toBe("paused");
  await stop();
  await expect(resume).toBeDisabled();
  await boot();
  await page.goto(launchUrl);
  await ready(page);
  await expect(resume).toBeVisible();
  expect(cli("doctor").clock.remaining_ms).toBe(frozen.remaining_ms);
  const resumed = cli("resume", session.id).clock;
  expect(resumed.remaining_ms).toBe(frozen.remaining_ms);
  expect(resumed.session.deadline_utc_ms).toBeGreaterThan(session.deadline_utc_ms);
  await expect(pause).toBeVisible();
  expect(cli("pause", session.id).clock.state).toBe("paused");
  await resume.click();
  await expect(pause).toBeVisible();
  expect(snap().submitted_state).toBe("running");
  await button(page, "Reset timer").click();
  await expect(button(page, "Set timer")).toBeVisible();
  expect(cli("doctor").clock.state).toBe("idle");
  expect(hook("later follow-up")).toBeNull();
  await expect(editor(page)).toHaveText("preserved");

  const next = cli("start", launch(), "90").clock.session;
  for (const [thread, id] of [
    ["unknown", next.id],
    [owner, session.id],
  ]) {
    const result = spawnSync("../bridge.sh", ["reset", id], {
      cwd: join(dir, "practice"),
      env: { ...env, CODEX_THREAD_ID: thread },
    });
    expect(result.status).toBe(1);
    expect(JSON.parse(result.stdout).error).toBe("wrong_thread");
  }
  await pause.click();
  await expect(resume).toBeVisible();
  expect(cli("reset", next.id).clock.state).toBe("idle");
  await expect(button(page, "Set timer")).toBeVisible();
  expect(hook("follow-up")).toBeNull();
});

test("Codex can stop early and review work until reset", async ({ page }) => {
  const { id } = cli("start", launch(), "90").clock.session;
  await type(page, "feedback");
  const stopped = cli("stop", id);
  expect(stopped.clock).toMatchObject({ state: "closed", remaining_ms: 0 });
  await expect(page.getByRole("timer")).toHaveText("Ended");
  await expect(button(page, "New practice timer")).toBeVisible();
  expect(snap()).toMatchObject({ submitted_state: "closed", code: "feedback" });
  expect(cli("finish", id).closed_now).toBe(false);
  expect(cli("reset", id).clock.state).toBe("idle");
  await expect(button(page, "Set timer")).toBeVisible();
  expect(hook("follow-up")).toBeNull();
});

test("resetting a Codex timer discards an in-flight snapshot", async ({ page }) => {
  cli("start", launch(), "90");
  await expect(button(page, "Pause timer")).toBeVisible();
  await page.evaluate(() => {
    const send = WebSocket.prototype.send;
    WebSocket.prototype.send = function (data) {
      if (JSON.parse(data).Rendered) {
        window.finishExport = () => send.call(this, data);
        return;
      }
      return send.call(this, data);
    };
  });
  const child = spawn(bridgePath, ["snapshot"], { cwd: dir, env });
  let response = "";
  child.stdout.on("data", (data) => (response += data));
  const closed = once(child, "close");
  await page.waitForFunction(() => !!window.finishExport);
  await button(page, "Reset timer").click();
  await expect(button(page, "Set timer")).toBeVisible();
  await page.evaluate(() => window.finishExport());
  await closed;
  expect(JSON.parse(response).error).toBe("wrong_thread");
  expect(readdirSync(join(dir, ".codr/snapshots"))).toEqual([]);
  expect(hook("later follow-up")).toBeNull();
});

test("Codex timer rejects stale controls and still supports normal expiry and follow-up", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const send = WebSocket.prototype.send;
    WebSocket.prototype.send = function (data) {
      if (JSON.parse(data) === "Ready") window.editorSocket = this;
      return send.call(this, data);
    };
  });
  await page.reload();
  await ready(page);
  const session = cli("start", launch(), "3").clock.session;
  await expect(button(page, "Pause timer")).toBeVisible();
  await page.evaluate((expected_id) => {
    window.editorSocket.send(JSON.stringify({ Practice: { expected_id, action: "Reset" } }));
  }, randomUUID());
  await expect(page.getByText("This timer action is unavailable.")).toBeVisible();
  expect(cli("doctor").clock.session).toEqual(session);
  await expect(page.getByRole("timer")).toHaveText("Time’s up");
  await expect(button(page, "Pause timer")).toHaveCount(0);
  await expect(button(page, "Reset timer")).toBeVisible();
  expect(snap().submitted_state).toBe("expired");
  expect(cli("finish", session.id).closed_now).toBe(true);
  await expect(button(page, "New practice timer")).toBeVisible();
  for (const width of [780, 1100, 1210, 1380]) {
    await page.setViewportSize({ width, height: 720 });
    const nav = await page.locator("header nav").boundingBox();
    const status = await page.locator("header .right").boundingBox();
    expect(nav.x + nav.width, `toolbar at ${width}px`).toBeLessThan(status.x);
  }
  await button(page, "New practice timer").click();
  await expect(page.getByText(/stops sharing work with the previous chat/)).toBeVisible();
  await button(page, "Start timer").click();
  await expect(button(page, "Pause timer")).toBeVisible();
  expect(hook("later follow-up")).toBeNull();
});
