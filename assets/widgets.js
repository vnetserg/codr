import React from "react";
import { createRoot } from "react-dom/client";
import { Excalidraw, exportToBlob } from "@excalidraw/excalidraw";
import { EditorState, Compartment } from "@codemirror/state";
import {
  EditorView,
  keymap,
  lineNumbers,
  highlightActiveLine,
  highlightActiveLineGutter,
  drawSelection,
} from "@codemirror/view";
import {
  history,
  defaultKeymap,
  historyKeymap,
  indentWithTab,
  isolateHistory,
} from "@codemirror/commands";
import { closeBrackets, closeBracketsKeymap, insertBracket } from "@codemirror/autocomplete";
import { highlightSelectionMatches, search, searchKeymap } from "@codemirror/search";
import {
  bracketMatching,
  foldGutter,
  foldKeymap,
  HighlightStyle,
  indentOnInput,
  indentUnit,
  syntaxHighlighting,
} from "@codemirror/language";
import { tags as t } from "@lezer/highlight";
import { indentationMarkers } from "@replit/codemirror-indentation-markers";
import { Vim, vim, getCM } from "@replit/codemirror-vim";
import { rustLanguage } from "@codemirror/lang-rust";

const nordHighlight = HighlightStyle.define([
  { tag: [t.keyword, t.operator, t.bool], color: "var(--nord9)" },
  { tag: [t.function(t.variableName), t.function(t.propertyName), t.macroName], color: "var(--nord8)" },
  { tag: [t.typeName, t.namespace], color: "var(--nord7)" },
  { tag: t.punctuation, color: "var(--nord6)" },
  { tag: t.string, color: "var(--nord14)" },
  { tag: t.number, color: "var(--nord15)" },
  { tag: [t.meta, t.special(t.variableName), t.labelName], color: "var(--nord12)" },
  { tag: t.escape, color: "var(--nord13)" },
  { tag: t.comment, color: "var(--muted)" },
  { tag: t.invalid, color: "var(--nord11)" },
]);

const languages = {
  rust: [
    rustLanguage,
    // Apostrophes introduce lifetimes and labels. Keep Rust's string prefixes.
    rustLanguage.data.of({
      closeBrackets: { brackets: ["(", "[", "{", '"'], stringPrefixes: ["b", "r", "br"] },
    }),
    indentUnit.of("    "),
    indentOnInput(),
    indentationMarkers({ colors: { dark: "var(--nord2)", activeDark: "var(--nord10)" } }),
    foldGutter(),
    closeBrackets(),
    // Keep the bracket keymap before the default Backspace binding and after Vim.
    keymap.of([...closeBracketsKeymap, ...foldKeymap]),
  ],
  text: [indentUnit.of("  ")],
};
const lang = new Compartment(),
  keys = new Compartment();

// Register once across Vim toggles. Leave ordinary Visual-mode motions intact.
Vim.defineAction("wrapSelection", (adapter, { selectedCharacter }) => {
  const editor = adapter.cm6;
  const { state } = editor;
  const { main } = state.selection;
  if (main.empty || !state.languageDataAt("closeBrackets", main.from).length) return;
  const wrap = insertBracket(state, selectedCharacter);
  if (!wrap) return;
  Vim.exitVisualMode(adapter, false);
  editor.dispatch({ changes: wrap.changes, selection: { anchor: main.from }, userEvent: "input.type" });
});
Vim.mapCommand("\\<character>", "action", "wrapSelection", {}, { context: "visual" });

let board, root, view, language, notify, cm;
const mode = (e) => notify("mode", e.mode);
function watchVim() {
  cm = getCM(view);
  cm?.on("vim-mode-change", mode);
  notify("mode", cm ? "normal" : "off");
}

export function source() {
  return view.state.doc.toString();
}

// Sending the whitespace edits separately lets CodeMirror map cursors and
// selections through reindentation. rustfmt can also rewrite imports or commas.
function formatChanges(before, after) {
  const changes = [];
  let a = 0,
    b = 0;
  while (a < before.length || b < after.length) {
    if (before[a] === after[b]) {
      a++;
      b++;
      continue;
    }
    const from = a,
      start = b;
    while (a < before.length && /\s/.test(before[a])) a++;
    while (b < after.length && /\s/.test(after[b])) b++;
    if (before[a] !== after[b]) return { from: 0, to: before.length, insert: after };
    changes.push({ from, to: a, insert: after.slice(start, b) });
  }
  return changes;
}

export function applyFormat(original, formatted) {
  if (language !== "rust" || original !== source()) return false;
  if (formatted !== original) {
    const changes = view.state.changes(formatChanges(original, formatted));
    view.dispatch({
      changes,
      selection: view.state.selection.map(changes, 1),
      annotations: isolateHistory.of("full"),
      userEvent: "input.format",
    });
  }
  // Don't pull focus back if the user moved on to the board or timer.
  if (document.activeElement.matches("body, button.format")) view.focus();
  return true;
}

export function jumpTo(line, column) {
  const doc = view.state.doc;
  if (!line || line > doc.lines || !column) return;
  const target = doc.line(line);
  // rustc counts characters from 1. CodeMirror offsets use UTF-16 code units.
  const anchor =
    target.from +
    Array.from(target.text)
      .slice(0, column - 1)
      .join("").length;
  view.dispatch({ selection: { anchor }, scrollIntoView: true });
  view.focus();
}

export function mount(json, callback) {
  if (root || view) throw Error("Widgets already mounted");
  const work = JSON.parse(json);
  language = work.language;
  notify = callback;
  view = new EditorView({
    parent: document.getElementById("code"),
    state: EditorState.create({
      doc: work.code,
      extensions: [
        EditorView.domEventHandlers({
          keydown(event) {
            if (
              language !== "rust" ||
              event.key !== "Enter" ||
              !(event.ctrlKey || event.metaKey) ||
              event.shiftKey ||
              event.altKey ||
              event.isComposing
            )
              return false;
            if (!event.repeat) notify("run", "");
            return true;
          },
        }),
        keys.of(vim()),
        lineNumbers(),
        highlightActiveLineGutter(),
        highlightActiveLine(),
        drawSelection({ cursorBlinkRate: 0 }),
        history(),
        search(),
        highlightSelectionMatches(),
        bracketMatching(),
        lang.of(languages[language]),
        EditorView.darkTheme.of(true),
        syntaxHighlighting(nordHighlight),
        keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap, indentWithTab]),
        EditorView.contentAttributes.of({ "aria-label": "Source code", spellcheck: "false" }),
        EditorView.updateListener.of((u) => {
          if (u.docChanged) notify("edit", "code");
          if (u.selectionSet || u.docChanged) {
            const pos = u.state.selection.main.head,
              line = u.state.doc.lineAt(pos);
            notify("cursor", "Ln " + line.number + "   Col " + (pos - line.from + 1));
          }
        }),
      ],
    }),
  });
  watchVim();
  root = createRoot(document.getElementById("board"));
  let previous;
  return new Promise((resolve, reject) => {
    const timeout = setTimeout(() => reject(Error("Board unavailable")), 10000);
    root.render(
      React.createElement(Excalidraw, {
        initialData: work.scene,
        theme: "dark",
        handleKeyboardGlobally: false,
        autoFocus: false,
        detectScroll: false,
        validateEmbeddable: false,
        UIOptions: {
          canvasActions: {
            toggleTheme: false,
            loadScene: false,
            saveToActiveFile: false,
            export: false,
            saveAsImage: false,
          },
        },
        excalidrawAPI: (api) => {
          board = api;
        },
        onChange: (elements, state, files) => {
          const sig = JSON.stringify([
            state.viewBackgroundColor,
            elements.map((e) => [e.id, e.versionNonce, e.isDeleted]),
            Object.keys(files),
          ]);
          if (previous === undefined) {
            clearTimeout(timeout);
            resolve();
          } else if (previous !== sig) notify("edit", "");
          previous = sig;
        },
      }),
    );
  });
}
export function setLanguage(next) {
  view.dispatch({ effects: lang.reconfigure(languages[next]) });
  language = next;
  notify("edit", "");
}
export function setVim(on) {
  cm?.off("vim-mode-change", mode);
  view.dispatch({ effects: keys.reconfigure(on ? vim() : []) });
  watchVim();
  view.focus();
}

// Synchronous serialization severs every reference to live widget data before export.
export function capture() {
  const state = board.getAppState(),
    all = board.getFiles(),
    files = {};
  const elements = board.getSceneElements().filter((e) => !e.isDeleted);
  for (const e of elements) if (e.fileId && all[e.fileId]) files[e.fileId] = all[e.fileId];
  return JSON.stringify({
    code: source(),
    language,
    scene: {
      type: "excalidraw",
      version: 2,
      elements,
      files,
      appState: { viewBackgroundColor: state.viewBackgroundColor },
    },
  });
}
export async function render(sceneJson) {
  const scene = JSON.parse(sceneJson);
  let blob;
  if (scene.elements.length) {
    await document.fonts.ready;
    blob = await exportToBlob({
      ...scene,
      appState: { ...scene.appState, exportBackground: true, exportEmbedScene: false },
      mimeType: "image/png",
      exportPadding: 32,
      getDimensions: (w, h) => {
        const scale = Math.min(2, 4096 / Math.max(w, h));
        return { width: Math.ceil(w * scale), height: Math.ceil(h * scale), scale };
      },
    });
  } else {
    const canvas = document.createElement("canvas");
    canvas.width = 480;
    canvas.height = 270;
    const ctx = canvas.getContext("2d");
    ctx.fillStyle = scene.appState.viewBackgroundColor;
    ctx.fillRect(0, 0, 480, 270);
    blob = await new Promise((resolve) => canvas.toBlob(resolve));
  }
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result.split(",")[1]);
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });
}
export function dispose() {
  cm?.off("vim-mode-change", mode);
  view?.destroy();
  root?.unmount();
  view = root = board = cm = notify = null;
}
