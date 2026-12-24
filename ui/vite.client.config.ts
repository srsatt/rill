import { defineConfig } from "vite";
import solid from "vite-plugin-solid";
import { fileURLToPath, URL } from "node:url";
import { readFileSync } from "node:fs";

export default defineConfig({
  base: "/static/",
  plugins: [solid(), {
    name: "oat-styles",
    generateBundle() {
      let icon = 0;
      const css = readFileSync(new URL("./node_modules/@knadh/oat/oat.min.css", import.meta.url), "utf8")
        .replace(/url\("data:image\/svg\+xml,([^"]+)"\)/g, (_match, encoded: string) => {
          const fileName = `oat-icon-${++icon}.svg`;
          this.emitFile({ type: "asset", fileName, source: decodeURIComponent(encoded) });
          return `url("/static/${fileName}")`;
        });
      this.emitFile({ type: "asset", fileName: "oat.min.css", source: css });
    },
  }],
  resolve: {
    alias: {
      "~": fileURLToPath(new URL("./src", import.meta.url))
    }
  },
  build: {
    outDir: "dist/client",
    // Keep hashed files referenced by pages that were open while dev rebuilds.
    // Clean release workspaces still start empty, while live pages avoid 404s.
    emptyOutDir: false,
    manifest: true,
    rollupOptions: {
      input: {
        modern: "src/modern-client.tsx"
      }
    }
  }
});
