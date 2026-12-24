import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, watch } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseEnv } from "node:util";

const root = new URL("..", import.meta.url).pathname;
let dotenv = {};
try { dotenv = parseEnv(readFileSync(join(root, ".env"), "utf8")); }
catch (error) { if (error.code !== "ENOENT") throw error; }
const llmUrl = process.env.LLM_URL ?? dotenv.LLM_URL;
const llmKey = process.env.LLM_KEY ?? dotenv.LLM_KEY;
const temporary = mkdtempSync(join(tmpdir(), "rill-dev-"));
const database = process.env.RILL_DEV_DATABASE_PATH ?? join(temporary, "rill.db");
const existingDatabase = existsSync(database);
const env = {
  ...process.env,
  RILL_DATABASE_PATH: database,
  RILL_BIND: "127.0.0.1:3000",
  RILL_PUBLIC_BASE_URL: "http://127.0.0.1:3000",
  RILL_STATIC_DIR: join(root, "ui/dist/client"),
  RILL_RENDERER_WASM: join(root, "artifacts/ui-renderer.cwasm"),
  RILL_MASTER_KEY: process.env.RILL_MASTER_KEY ?? "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
  RILL_ADMIN_PASSWORD: process.env.RILL_ADMIN_PASSWORD ?? "rill-development-password",
  RILL_DEV_RELOAD: "1",
};
if (llmUrl && llmKey) {
  const url = new URL(llmUrl);
  if (url.username || url.password || url.search || url.hash) throw new Error("LLM_URL must not contain credentials, query, or fragment");
  if (url.pathname === "/") url.pathname = "/v1/";
  else if (!url.pathname.endsWith("/")) url.pathname += "/";
  env.LLM_KEY = llmKey;
  env.RILL_RANKING_URL = url.href;
  env.RILL_SUMMARY_URL = url.href;
  env.RILL_RANKING_MODEL = process.env.RILL_RANKING_MODEL ?? dotenv.RILL_RANKING_MODEL ?? "openai/gpt-6-luna";
  env.RILL_SUMMARY_MODEL = process.env.RILL_SUMMARY_MODEL ?? dotenv.RILL_SUMMARY_MODEL ?? "openai/gpt-6.1-terra";
}

function run(program, args) {
  const result = spawnSync(program, args, { cwd: root, env, stdio: "inherit" });
  if (result.status !== 0) process.exit(result.status ?? 1);
}

function buildUi() {
  run("cargo", ["xtask", "build-assets"]);
}

buildUi();
if (!existingDatabase) run("cargo", ["run", "-p", "rill", "--", "--config", "config/development.toml", "admin", "create", "--username", "admin"]);

const fixture = spawn("node", ["tools/fixture-server.mjs"], { cwd: root, env, stdio: "inherit" });
let server;
let rebuilding = false;
let queuedUi = false;
let timer;

function startServer() {
  server?.kill("SIGTERM");
  server = spawn("cargo", ["run", "-p", "rill", "--", "--config", "config/development.toml", "serve"], {
    cwd: root, env, stdio: "inherit",
  });
}

async function rebuild(uiChanged) {
  if (rebuilding) { queuedUi ||= uiChanged; return; }
  rebuilding = true;
  if (uiChanged) buildUi();
  startServer();
  rebuilding = false;
  if (queuedUi) { queuedUi = false; await rebuild(true); }
}

function schedule(uiChanged) {
  clearTimeout(timer);
  timer = setTimeout(() => void rebuild(uiChanged), 150);
}

for (const [path, ui] of [["ui/src", true], ["ui/public", true], ["crates", true], ["migrations", false], ["config", false]]) {
  watch(join(root, path), { recursive: true }, () => schedule(ui));
}

const stop = () => {
  server?.kill("SIGTERM");
  fixture.kill("SIGTERM");
  if (!process.env.RILL_DEV_DATABASE_PATH) rmSync(temporary, { recursive: true, force: true });
  process.exit(0);
};
process.on("SIGINT", stop);
process.on("SIGTERM", stop);
startServer();
process.stdout.write("Rill dev: http://127.0.0.1:3000 (admin / rill-development-password)\n");
