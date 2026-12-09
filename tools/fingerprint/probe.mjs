// What websites can read about a running Magnetite: serves the probe page
// (probe.html) on this computer, waits until the instance has it open and
// prints what each copy of the page read. Nothing leaves the computer.
//
//   node tools/fingerprint/probe.mjs &          # prints the page's address
//   MAGNETITE_DEVTOOLS_PORT=9333 <magnetite> --no-import --mock-keychain \
//       --data-dir <a throw-away folder> http://127.0.0.1:8377/probe.html
//
// The address on the command line opens in a mini window, in the default
// profile. Open it in more places (an isolated tab, the private space,
// `http://localhost:8377/probe.html` as a second website) to compare: the
// line "same browser" names the pages a website could tell are one browser.
// `--json FILE` also writes everything read. Ends once the pages open after
// WAIT_MS (default 15000) are read. Needs Node 22 or later and a
// development build (release builds ignore the port).
import fs from "node:fs";
import http from "node:http";
import path from "node:path";

const devtools = `http://127.0.0.1:${process.env.MAGNETITE_DEVTOOLS_PORT ?? 9333}`;
const port = Number(process.env.PROBE_PORT ?? 8377);
const wait = Number(process.env.WAIT_MS ?? 15000);
const jsonAt = process.argv.indexOf("--json");
const jsonFile = jsonAt > 0 ? process.argv[jsonAt + 1] : undefined;
const here = path.dirname(new URL(import.meta.url).pathname);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// Every hint a server may ask a browser for: the page then shows which of
// them the browser sends.
const HINTS = [
  "Sec-CH-UA-Arch", "Sec-CH-UA-Bitness", "Sec-CH-UA-Full-Version-List", "Sec-CH-UA-Model",
  "Sec-CH-UA-Platform-Version", "Sec-CH-UA-WoW64", "Sec-CH-UA-Form-Factors", "Sec-CH-Device-Memory",
  "Sec-CH-DPR", "Sec-CH-Viewport-Width", "Sec-CH-Viewport-Height", "Sec-CH-Prefers-Color-Scheme",
  "Sec-CH-Prefers-Reduced-Motion", "Device-Memory", "DPR", "Viewport-Width", "Downlink", "ECT", "RTT", "Save-Data",
].join(", ");

const server = http.createServer((req, res) => {
  const { pathname } = new URL(req.url, "http://x");
  if (pathname === "/headers") {
    const { host: _, ...headers } = req.headers;
    res.writeHead(200, { "content-type": "application/json", "access-control-allow-origin": "*", "cache-control": "no-store" });
    res.end(JSON.stringify(headers));
  } else if (pathname === "/probe.html") {
    res.writeHead(200, { "content-type": "text/html; charset=utf-8", "accept-ch": HINTS, "cache-control": "no-store" });
    res.end(fs.readFileSync(path.join(here, "probe.html")));
  } else {
    res.writeHead(404).end();
  }
});
server.listen(port, "127.0.0.1");
console.log(`probe page: http://127.0.0.1:${port}/probe.html`);

/** What the probe page behind DevTools target `target` read. */
async function read(target) {
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    ws.addEventListener("open", resolve);
    ws.addEventListener("error", reject);
  });
  const reply = new Promise((resolve) => ws.addEventListener("message", (m) => resolve(JSON.parse(m.data))));
  // `__fp` settles with the result, also when the probe itself failed.
  ws.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { expression: "window.__fp", awaitPromise: true, returnByValue: true } }));
  const { result } = await reply;
  ws.close();
  return result?.result?.value;
}

const probes = async () =>
  (await fetch(`${devtools}/json`).then((r) => r.json(), () => [])).filter((t) => t.type === "page" && t.url.includes("/probe.html"));

// Wait for the first page, then for the others the user opens.
while ((await probes()).length === 0) await sleep(500);
await sleep(wait);

const pages = [];
for (const target of await probes()) {
  const result = await read(target);
  if (result) pages.push({ url: target.url, result });
}
server.close();

for (const { url, result: r } of pages) {
  if (r.fatal) {
    console.log(`\n${url}\n  the probe failed: ${r.fatal}`);
    continue;
  }
  console.log(`\n${url}`);
  const rows = {
    "fingerprint": r.stableHash,
    "canvas": `${r.canvas.hash}${r.canvas.sameTwice ? "" : " (differs from read to read)"}`,
    "WebGL": `${r.webgl.pixelHash}, ${r.webgl.unmaskedRenderer}`,
    "audio": r.audio.hash,
    "fonts": `${r.fonts.count} of the list, ${r.fonts.hash}`,
    "voices": `${r.voices.count}, ${r.voices.hash}`,
    "hardware": `${r.navigator.hardwareConcurrency} cores, ${r.navigator.deviceMemory} GB, battery ${r.battery ? "readable" : "not readable"}`,
    "keyboard": r.keyboard ? `layout readable (${r.keyboard.sample})` : "layout not readable",
    "languages": r.navigator.languages.join(", "),
    "direct connections": r.webrtc.length ? r.webrtc.join("; ") : "no address offered",
    "hints sent on request": Object.keys(r.headers).filter((h) => /^(sec-ch-|device-memory|dpr|viewport-width|downlink|ect|rtt)/.test(h)).length,
    "changed built-ins": r.tells.nonNative.length ? r.tells.nonNative.join(", ") : "none",
    "advertising interfaces": Object.entries(r.tells.adApis).filter(([, there]) => there).map(([name]) => name).join(", ") || "none",
  };
  for (const [name, value] of Object.entries(rows)) console.log(`  ${name.padEnd(24)}${value}`);
}

const byPrint = Map.groupBy(pages.filter((p) => !p.result.fatal), (p) => p.result.stableHash);
for (const [print, same] of byPrint) {
  if (same.length > 1) console.log(`\nsame browser (${print}): ${same.map((p) => p.url).join(", ")}`);
}
if (jsonFile) fs.writeFileSync(jsonFile, JSON.stringify(pages, null, 1));
