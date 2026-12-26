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
import { history, defaultKeymap, historyKeymap, indentWithTab } from "@codemirror/commands";
import { search, searchKeymap } from "@codemirror/search";
import {
  bracketMatching,
  indentOnInput,
  syntaxHighlighting,
  defaultHighlightStyle,
} from "@codemirror/language";
import { vim, getCM } from "@replit/codemirror-vim";
import { rust } from "@codemirror/lang-rust";
import { go } from "@codemirror/lang-go";

const syntax = (name) => ({ rust, go, text: () => [] })[name]();
const lang = new Compartment(),
  keys = new Compartment();
let board, root, view, language, notify, cm;
const mode = (e) => notify("mode", e.mode);
function watchVim() {
  cm = getCM(view);
  cm?.on("vim-mode-change", mode);
  notify("mode", cm ? "normal" : "off");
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
        keys.of(vim()),
        lineNumbers(),
        highlightActiveLineGutter(),
        highlightActiveLine(),
        drawSelection(),
        history(),
        search(),
        bracketMatching(),
        indentOnInput(),
        lang.of(syntax(language)),
        syntaxHighlighting(defaultHighlightStyle),
        keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap, indentWithTab]),
        EditorView.contentAttributes.of({ "aria-label": "Source code", spellcheck: "false" }),
        EditorView.updateListener.of((u) => {
          if (u.docChanged) notify("edit", "");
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
        handleKeyboardGlobally: false,
        autoFocus: false,
        detectScroll: false,
        validateEmbeddable: false,
        UIOptions: {
          canvasActions: {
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
  view.dispatch({ effects: lang.reconfigure(syntax(next)) });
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
    code: view.state.doc.toString(),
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
