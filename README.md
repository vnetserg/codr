# Codr

Open a local Excalidraw board and Vim-enabled CodeMirror pad. Practice solo with a timer and a local Rust playground, or conduct an interview in a **local Codex chat opened in [`practice/`](practice/)** using your existing subscription. The app works offline after setup. Codex still needs its usual connection.

## Start with Nix

From the Git root with flakes enabled, run

```sh
nix run .
```

Open the **full URL printed in the terminal**, including `?token=…`. The first run builds the server, bridge and browser assets. The launcher puts the flake's Rust toolchain and native linker first on the server's PATH. Run, Compile, Test and Format use that toolchain even if rustup is installed. On macOS the launcher also sets the Nix SDK path. The workspace stays in `.codr/` in your current directory.

Keep the server running from the **Git root** for both solo practice and Codex interviews. The launcher makes the matching bridge available automatically and leaves Cargo's `target/` directory alone. Run `./bridge.sh doctor` at the root or `../bridge.sh doctor` from `practice/` to check the same server. [Review the practice hook in Codex](#review-and-use-in-codex) before your first interview.

`nix build` creates `result/bin/codr` and `result/bin/codr-bridge`. Use `nix develop` for the same pinned Rust toolchain, including the WebAssembly target, rustfmt and Clippy, plus Node.js 24 and Git. The flake provides outputs for Apple Silicon macOS and x86-64 and ARM64 Linux.

## Build and start with Cargo

From the Git root on macOS, use stable Rust with Cargo, the `wasm32-unknown-unknown` target, Git, and Node with npm. Tested with Rust/Cargo 1.100.1, Node 24, npm 11 and Google Chrome. Run `rustup target list --installed` to check the WASM target. If missing, add it to your stable toolchain with `rustup target add wasm32-unknown-unknown --toolchain stable`.

```sh
npm ci
cargo run --locked --release -p xtask
```

The build pins the Rust and npm dependency trees. It runs Cargo for both targets, links the matching wasm-bindgen tooling directly and bundles the widgets, CSS and fonts with esbuild. No global Dioxus CLI, wasm-bindgen CLI or npm tools are needed. Rebuild after changing source. The runtime uses `target/release/server`, its sibling `site/` and the separate Codex `bridge` binary. Keep `rustc`, `rustfmt` and the native linker on the server's PATH for the playground.

From the root in Terminal, run one command and leave it running.

```sh
./target/release/server
```

## Using the workspace

Open the terminal link in one tab. It looks like `http://127.0.0.1:4317/?token=…`. **Keep the link private.** Anyone with it and access to the loopback server can run code as your local account. Keep it out of chat, screenshots and shared logs.

Each start creates a fresh token. Codr exchanges the token for a session cookie and redirects to a URL without the token. Reloading that page works until you restart the server or clear the cookie. After a restart, open the new terminal link. Missing, invalid or expired credentials return HTTP 401. The page, its assets and the WebSocket that accepts playground commands all require authentication.

The local Codex bridge and CLI still use the workspace files without a browser token. Their protocol has no command to compile or run code.

Wait for **Connected** and **Idle** on a new workspace. Switch layouts or drag the divider. Click the intended pane before using shortcuts. In the pad press `i` to insert and Escape for normal mode. Use the language selector or switch Vim off without replacing your buffer.

The workspace uses the dark [Nord palette](https://www.nordtheme.com/docs/colors-and-palettes/). The board displays in dark mode while saved scenes and PNG snapshots keep their original drawing colors.

### Practice without Codex

With the local server running, click **Set timer** in the toolbar. Choose 15, 30, 45 or 60 minutes, or enter minutes and seconds, then click **Start timer**. No chat, skill or hook is needed.

* Pause and resume beside the countdown. Reset returns to Idle. After **Time’s up**, press play to repeat the same duration. The board and code stay editable throughout.
* The server saves the deadline or the exact paused time. You can reload or restart without losing either. Controls are disabled while disconnected. Reset a running or paused practice timer before starting a Codex interview.
* A lock and **Codex** label mark a read-only interview timer. It stays locked at zero until Codex closes the round on your next message. After that, **New practice timer** lets you start a separate solo round. Starting it stops sharing work with the previous chat and keeps both editors intact.

### Editing code

Tab and Shift+Tab indent and dedent. Rust uses four spaces and plain text uses two. Changing languages keeps existing whitespace intact. Older Go buffers reopen as plain text. Autocomplete stays disabled.

* Rust pairs `()`, `[]`, `{}` and double quotes. It leaves apostrophes and angle brackets alone for lifetimes and comparisons. Plain text leaves all delimiters alone.
* Press Enter inside an empty brace pair to open an indented block. Backspace removes an empty pair. Type an automatically inserted closing character to move past it.
* Select text to highlight other occurrences. To wrap a selection, type the opener with Vim off. In Vim Visual mode, press backslash followed by the opener, for example `\(` to wrap in parentheses. This keeps Vim's usual bracket motions available.
* Follow the vertical guides to see nesting. Click a chevron beside a line number to fold or unfold a block. Captures always include folded code.

### Rust playground

**Run only trusted code.** Compilation and execution use the server's local account and permissions, including access to files, environment variables and the network. Keep the server on loopback.

* **Run** or **⌘+Enter** / **Ctrl+Enter** in the Rust editor compiles the current buffer and runs `fn main()`. Try `fn main() { println!("Hello!"); }`.
* **Format** runs local `rustfmt` on the Rust buffer only when clicked. Saving and running leave the source untouched. Undo reverses formatting in one step. If parsing fails or you edit while formatting, the editor keeps your text. With rustup, install the formatter with `rustup component add rustfmt` if needed.
* Open the arrow beside Run for **Compile** to build a library without executing it or requiring `main`, or **Test** to build and run `#[test]` functions.
* The panel shows compiler diagnostics, stdout, stderr and the result. Click a compiler location to jump to the source. Editing the code marks the previous output as changed and disables stale links. **Stop** cancels the current action. Closing the tab also stops it. Output stays out of autosaves and Codex snapshots.
* Each action uses a fresh temporary directory and the local Rust toolchain (2024 edition). Use a single file with the standard library. There is no Cargo dependency resolution or interactive stdin. Compilation has 30 seconds, execution and formatting each have 10 seconds, and each stage has a 128 KiB combined output limit.

## Review and use in Codex

Use two local Codex projects in the same checkout.

| Open in Codex | What to use it for |
| --- | --- |
| Repository root | Develop Codr. Root chats load neither the interview hook nor the skill. |
| [`practice/`](practice/) | Solve problems with the interview hook and `$mock-interview` skill. |

After upgrading, restart the server from the root and open fresh chats so Codex loads the new layout. Changing directories in a shell inside an existing chat does not switch that chat's project. Saved work, timers and snapshots stay in the original `.codr/` directory.

1. Open `practice/` as a local project. Review [the hook](practice/.codex/hooks.json), [the launcher](bridge.sh), [the Rust bridge](crates/bridge/src/main.rs) and [the skill](practice/.agents/skills/mock-interview/SKILL.md). The hook executes the already-built binary from the Git root for each submission in this project. Rebuild from source you trust.
2. In the desktop app select **Review hooks** in the composer or go to **Settings → Hooks**. Review and trust this project's synchronous `UserPromptSubmit` command if satisfied. Recheck after changes. Keep the standard workspace sandbox. See [OpenAI's hook reference](https://learn.chatgpt.com/docs/hooks) and [local skill discovery](https://learn.chatgpt.com/docs/build-skills).
3. Start a **fresh local chat** here. Select `$mock-interview` in the composer and send `Start mock interview` on its own first line after the mention, followed by the entire Markdown brief in that same message. Use one mention. Copy either complete [system design prompt](examples/design.md) or [Rust prompt](examples/rust.md) for a full round. If you omit the total duration, Codex should ask before starting.
4. Dictate or type in Codex, review the transcription and press Send. Codex starts the interview countdown automatically. The brief controls the interview. **Last captured** means the server published a fresh copy. Only a tool read or image inspection can establish what Codex actually examined.

## One-minute desktop smoke test

With the server running and the tab connected, send this as one message in a new local chat in `practice/`.

```text
$mock-interview Start mock interview
Run a 60-second interview. Ask me to design a counter for unique riders boarding a ferry. On my next reply, briefly identify one label and one code identifier you actually inspected. Evaluate whether I define uniqueness clearly. Keep the evaluation private until I ask for feedback.
```

* Check for one countdown and an opening question. Draw an arrow, double-click it to label it `pier`, type `let boarding = 0;` in insert mode and hide either pane. Immediately send “Here is my first idea.” Verify the capture time, both revisions and Codex's observations.
* Wait silently for **Time’s up**. There should be no Codex turn. Edit both artifacts, then send “Please give me feedback now.” Expect one closing and feedback together, without another question.
* Edit again, wait for **Saved**, reload and ask for feedback on the revision. The clock stays at zero and the closing should not repeat. Close the tab and send another reply to check the stale-state disclosure.

## How it works

* Dioxus owns the page, timer and WebSocket. [The adapter](assets/widgets.js) mounts React only for Excalidraw and creates CodeMirror directly. Both containers stay mounted. The build removes the pinned Excalidraw font CDN fallback and maps its legacy unload listener to pagehide.
* Axum listens on IPv4 loopback, checks Host and Origin, grants one editing connection and serves only packaged assets. It persists UTC epoch milliseconds, measuring elapsed time monotonically between restarts. Expiry never generates a message. The hook records submission time before capture so a deadline crossed during rendering can be distinguished from an already-expired submission.
* The Rust hook hashes the real session and turn IDs. It ignores unrelated submissions. A ten-minute launch handle binds the start to the originating chat and doubles as its idempotency key. A running timer cannot be replaced. After expiry, starting a new round changes the binding and retains the work. Finish closes once and keeps follow-ups bound.
* After locking the workspace the server records its bridge path in `.codr/bridge-path`. The launcher prefers the recorded Nix package, then checks `target/release/bridge` and `result/bin/codr-bridge` relative to the checkout. It never invokes a build tool during a prompt.
* The CLI exchanges atomic files in `practice/.codr-inbox/`. This keeps bridge writes inside the practice sandbox without network access. Standalone runs without a `practice/` directory use `.codr/inbox/`. The skill uses `start HANDLE SECONDS`, `snapshot` and `finish SESSION_UUID`. Without hook context it discloses degraded mode and uses `launch` or `snapshot` with the thread identity exposed by Codex. Never set another thread's ID. A new start waits up to five seconds for the editor, capture up to four seconds, CLI requests eight seconds and the hook twelve.
* Each turn requests a synchronous copy of both widgets, including referenced files. Rust flushes it separately from ordinary 220 ms autosaves and pins its revisions while the full scene renders. Matching board revisions can reuse a PNG. A late export cannot replace another turn. Each immutable `.codr/snapshots/UUID/` contains `meta.json`, `code.txt`, `summary.json`, `scene.excalidraw` and, when available, `board.png`. A timeout, disconnect or failed export is marked explicitly. Saved evidence can miss unsynced edits.
* The brief and transcript stay in Codex. Source and drawings remain in plaintext on disk and enter Codex context when inspected. Treat the local OS account and checkout as trusted. Snapshots accumulate until archived or removed. Browser storage holds pending edits while awaiting acknowledgment. Large scenes can exceed browser storage, the 32 MiB WebSocket limit or the export timeout. PNGs are capped at 4096 pixels on their longest edge.

## Troubleshooting and removal

* If the skill or hook is absent, open a fresh **local** chat in `practice/` and check project trust, hook review and the built binary. Cloud orchestration or managed policy can prevent local command hooks. With no usable thread identity or backend, stop and restore the connection. Do not disable sandboxing.
* If `doctor` reports `offline`, run the server from the same Git root. If `editor_ready` is false or the browser reports an authentication error, open the full link from the latest server start. Close a duplicate tab and reload the tab you want to use. On conflict, copy the work before reloading. Use `CODR_PORT=4318 ./target/release/server` and the printed link if the port is occupied.
* For a **clean reset**, first wait for Saved, close the tab and stop the server with Ctrl-C. From the root run `mv .codr "../codr-backup-$(date +%Y%m%d-%H%M%S)"` and restart. This archives the binding, deadline, work and snapshots together. A fresh workspace ignores old browser drafts. Restore by stopping again and moving the backup back to `.codr` with no existing directory there.
* To remove the integration, disable the practice hook in Settings, stop the server and remove `practice/.codex/hooks.json` and `practice/.agents/skills/mock-interview/`. Reopen the project. To uninstall everything, archive work first, delete this dedicated checkout including generated `target/`, `node_modules/` and `.codr/`, then clear site data for the loopback origin. No global configuration is required.

## Verification

`nix flake check` builds the package and runs the native tests. To test the Nix package in Chrome, run `nix build`, then `CODR_TEST_PACKAGE=./result npm test` with npm dependencies installed. The tests start the server with an empty PATH and no local bridge, check that Nix leaves `target/` untouched, and exercise `./bridge.sh` through the project hook and CLI.

Run the following from the root with npm dependencies installed and Chrome available. The xtask includes both native release builds and the WASM release build.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked -p web --target wasm32-unknown-unknown -- -D warnings
cargo test --locked
cargo run --locked --release -p xtask
npm test
```

Playwright uses the packaged app, real keyboard and canvas input, a separate server on port 14317 and isolated Git directories under `target/`. It simulates Codex hook stdin and CLI operations, including finish. It checks files, revisions, timing, isolation, recovery and browser behavior. The smoke test above verifies actual model inspection, conversational pacing and feedback.
