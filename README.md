# Codr

> This project is 100% vibe-coded. Use it at your own risk.

Codr is a local workspace for coding and system design interviews.
Use the Rust editor and Excalidraw board side by side in your browser.
Practice solo or have Codex interview you.

## Start with Nix

With Nix flakes enabled, run this from the repository root.

```sh
nix run .
```

Nix sets up the Rust toolchain and the Codex bridge automatically.
Leave the server running and open the **full URL printed in the terminal** in
one browser tab. Keep the link private. Each restart gives you a new one.

Codr saves your code, board, and timer in `.codr/`.

## Practice solo

Click **Set timer**, choose a duration, and click **Start timer**.
You can pause, resume, or reset the countdown.

In the editor, press `i` to type or switch off **Vim**. Click **Run** to try
your code. The arrow beside it opens **Compile** and **Test**.
Click **Format** to run `rustfmt`. Saving leaves your formatting alone.

## Interview with Codex

Keep the browser tab connected and reset any active solo timer.

1. Open [`practice/`](practice/) as a local project in Codex. Chats at the repository root skip the interview hook.
2. In **Settings → Hooks**, review and trust the [practice hook](practice/.codex/hooks.json).
3. Start a fresh chat and send the following as one message.

```text
$mock-interview Start mock interview

Give me a 30-minute Rust interview on merging overlapping intervals.
Ask one question at a time. Give hints only if I ask.
```

Codex controls the timer. Each time you reply in the interview chat, the hook
captures your code and board for Codex to review. When time runs out, send
“Please give me feedback” to wrap up.

For longer examples, try the [Rust interview](examples/rust.md) or
[system design interview](examples/design.md).

## Screenshots

This Rust example encodes numeric IDs in Base62 to generate short links.

![Codr’s Rust editor showing the Base62 encoder and three short links from a successful run](docs/screenshots/rust.png)

The board shows how the same service creates links, redirects visitors, and
records clicks.

![URL shortener design in Excalidraw with a Redis cache, Postgres storage, and a Kafka stream for click analytics](docs/screenshots/system-design.png)
