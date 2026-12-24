import { defineConfig } from "vite";
import solid from "vite-plugin-solid";

export default defineConfig({
  root: "card-lab",
  publicDir: false,
  plugins: [solid()],
  server: { host: "127.0.0.1", port: 39771, strictPort: true },
  preview: { host: "127.0.0.1", port: 39771, strictPort: true },
  build: { outDir: "../dist/cards", emptyOutDir: true }
});
