// Run from the repository root. The review-acceptance binary uses an isolated database.
import { execFileSync, spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import http from "node:http";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { once } from "node:events";

// Opt in to a real component download and a deliberately failed primary on Unix.
const cef = process.argv.includes("--cef");
const fallback = process.argv.includes("--fallback");
if (fallback && process.platform === "win32") throw Error("Fallback fixture requires /usr/bin/false");
const host = "127.0.0.1";
const devUrl = "http://127.0.0.1:14379";
// WebKit suspends preview frames when another window completely covers the fixture.
const { app: config } = JSON.parse(readFileSync("apps/desktop/src-tauri/tauri.conf.json", "utf8"));
const windows = config.windows.map(window => ({ ...window, alwaysOnTop: true }));
const build = execFileSync("cargo", [
  "build", "--locked", "-p", "desktop", "--features", "review-acceptance", "--bin", "desktop",
  "--message-format=json-render-diagnostics",
], {
  env: { ...process.env, TAURI_CONFIG: JSON.stringify({ build: { devUrl }, app: { windows } }) },
  encoding: "utf8", maxBuffer: 64 * 1024 ** 2, stdio: ["ignore", "pipe", "inherit"],
});
const binary = build.trim().split("\n").map(line => JSON.parse(line))
  .find(message => message.target?.name === "desktop" && message.executable)?.executable;
if (!binary) throw Error("Missing isolated desktop executable");

const { createServer } = await import(pathToFileURL(resolve("apps/desktop/node_modules/vite/dist/node/index.js")));
const vite = await createServer({
  root: resolve("apps/desktop"), server: { middlewareMode: true, hmr: false }, appType: "custom",
});
const source = readFileSync(new URL(cef ? "./fixtures/cef.html" : "./fixtures/browser-use.html", import.meta.url), "utf8");
const { promise, resolve: finish } = Promise.withResolvers();
const server = http.createServer(async (req, res) => {
  if (req.url === "/" || req.url === "/index.html") {
    res.setHeader("Content-Type", "text/html");
    res.end(await vite.transformIndexHtml("/", source.replace("const fallback = false;", "const fallback = " + fallback + ";")));
  } else if (req.url.startsWith("/results?")) {
    const message = new URL(req.url, devUrl).searchParams.get("message");
    console.log(message);
    res.end("OK");
    if (message?.startsWith("END ")) finish(message);
  } else vite.middlewares(req, res);
});
const page = http.createServer((req, res) => {
  if (cef && req.url === "/slow") {
    setTimeout(() => res.end(`<!doctype html><title>burst</title><script>
      for (let i = 0; i < 1200; i++) console.log("burst", i, "x".repeat(512));
      document.title = "survived";
    </script>`), 2000);
    return;
  }
  res.setHeader("Content-Type", "text/html");
  res.end(`<!doctype html><title>native</title>
    <style>body{margin:0;background:white;font:20px system-ui}
    div{width:60px;height:60px;background:green;animation:a 0.8s infinite alternate linear}
    @keyframes a{to{transform:translateX(250px)}}</style>
    <body><div></div>Browser acceptance
    ${cef ? `<div style="height:150vh;visibility:hidden"></div><section id="moving" style="position:absolute;top:42%;left:44%;width:30%;height:15%;background:#ececec">Target</section>
    <script>
    window.addEventListener("pointerdown", () => {
      if (document.querySelector("[popover]")) setTimeout(()=>document.querySelector("#moving").style.left="5%",180);
    },true);
    </script>` : ""}
    <script>let n=0; document.onclick=()=>{ document.title=String(++n);
      document.body.style.background=n%2?'black':'white'; };</script>`);
});

let app;
let timeout;
try {
  page.listen(14380, host);
  await once(page, "listening");
  server.listen(14379, host);
  await once(server, "listening");
  app = spawn(binary, [], { env: { ...process.env, DOGCODES_REVIEW_MANUAL: "1", ...(cef && { DOGCODES_TEST_CEF: "1" }), ...(fallback && { DOGCODES_CHROMIUM_PATH: "/usr/bin/false" }) }, stdio: "inherit" });
  app.on("exit", () => finish("Desktop exited early"));
  timeout = setTimeout(() => finish("Desktop acceptance timed out"), cef ? 300000 : fallback ? 180000 : 45000);
  const status = await promise;
  if (status !== "END ok") throw Error(status);
} finally {
  clearTimeout(timeout);
  app?.kill();
  server.close();
  page.close();
  await vite.close();
}
