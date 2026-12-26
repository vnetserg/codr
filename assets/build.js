import { build } from "esbuild";
import { copyFile, cp, readFile } from "node:fs/promises";
const outdir = "target/release/site";
const excalidraw = "node_modules/@excalidraw/excalidraw/dist/prod";
// 0.18.1 always adds esm.sh even with EXCALIDRAW_ASSET_PATH set. FontFace
// checks all candidate origins, so remove that secondary source at build time.
let removedFallback = false;
await build({
  plugins: [
    {
      name: "local-fonts",
      setup(builder) {
        // Excalidraw uses unload only to reset its blur state. Modern Chrome
        // blocks it. Use the supported pagehide lifecycle event instead.
        builder.onLoad({ filter: /excalidraw\/dist\/prod\/index\.js$/ }, async ({ path }) => ({
          contents: (await readFile(path, "utf8")).replace(
            'window,"unload",this.onUnload',
            'window,"pagehide",this.onUnload',
          ),
        }));
        builder.onLoad({ filter: /excalidraw\/dist\/prod\/chunk-.*\.js$/ }, async ({ path }) => {
          const source = await readFile(path, "utf8");
          const fallback = "r.push(new URL(n,jn.ASSETS_FALLBACK_URL)),";
          if (!source.includes(fallback)) return;
          removedFallback = true;
          return { contents: source.replace(fallback, "") };
        });
      },
    },
  ],
  entryPoints: ["assets/widgets.js"],
  outdir,
  bundle: true,
  format: "esm",
  splitting: true,
  target: "es2022",
  minify: true,
  conditions: ["production"],
  define: { "process.env.NODE_ENV": '"production"' },
  chunkNames: "chunks/[name]-[hash]",
  legalComments: "linked",
});
if (!removedFallback) throw Error("Verify Excalidraw font URLs before updating");
await cp(excalidraw + "/fonts", outdir + "/fonts", { recursive: true });
await copyFile(excalidraw + "/index.css", outdir + "/excalidraw.css");
for (const file of ["index.html", "boot.js", "desk.css"])
  await copyFile("assets/" + file, outdir + "/" + file);
