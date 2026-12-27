# Codr

Codr is a tool for AI-assisted SE interview practice. It supports system design problems and coding exercises in Rust.

> Disclaimer: this project is 100% vibe-coded. Use it at your own risk.

<p align="center">
  <a href="docs/screenshots/system-design.png?raw=true"><img src="docs/screenshots/system-design.png" width="49%" alt="System design board showing a URL shortener with Redis, Postgres, and Kafka"></a>
  <a href="docs/screenshots/rust.png?raw=true"><img src="docs/screenshots/rust.png" width="49%" alt="Rust editor showing a Base62 encoder and its output"></a>
</p>

## Start with Nix

With Nix flakes enabled, run this from the repository root.

```sh
nix run .
```

Nix sets up the Rust toolchain and the Codex bridge automatically.
Leave the server running and open the **full URL printed in the terminal** in
one browser tab. Keep the link private. After login you can return to
`http://localhost:4317/` until the server restarts. Then use the new link.

Only run Codr alongside local services you trust. Your browser can send
the login cookie to other services on `localhost`, even on different ports.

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

The skill starts the interview through the local bridge. Once it starts,
the hook captures your code and board on each reply in that chat, even while
paused. You can pause, resume, or reset the timer in the browser or ask Codex
to do it.

To finish early, ask Codex to stop the timer. You can still ask for feedback
after stopping or when time runs out. **Reset** returns the timer to Idle and
stops sharing with that chat. Your code and board stay in place.

For longer examples, try the [Rust interview](examples/rust.md) or
[system design interview](examples/design.md).
