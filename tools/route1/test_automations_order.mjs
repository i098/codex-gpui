import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { clockSource, fallbackOrderMatches, mixSeed, parseFallbackOrder } from "./capture.mjs";

const wanted = parseFallbackOrder("Weekly finances update|Email monitor|Find flights for a trip");
assert.deepEqual(wanted, ["Weekly finances update", "Email monitor", "Find flights for a trip"]);
assert.deepEqual(parseFallbackOrder(""), []);
assert.deepEqual(parseFallbackOrder(undefined), []);
assert.equal(fallbackOrderMatches(["A", "B", "C", "Email monitor", "Sleep coaching", "Weekly finances update"], wanted), false);
assert.equal(fallbackOrderMatches(["A", "B", "C", "Weekly finances update", "Email monitor", "Find flights for a trip"], wanted), true);
assert.equal(fallbackOrderMatches(["A", "B", "C", "Email monitor", "Weekly finances update", "Find flights for a trip"], wanted), false);
assert.equal(fallbackOrderMatches(["A", "B", "C", "Weekly finances update", "Email monitor"], wanted), false);
assert.equal(fallbackOrderMatches(["A", "B", "C"], []), true);

const uniqueSeeds = new Set(Array.from({ length: 100 }, (_, i) => mixSeed(42 + i)));
assert.equal(uniqueSeeds.size, 100);

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "route1-automations-"));

function encodeFrame(text) {
  const payload = Buffer.from(text, "utf8");
  const len = payload.length;
  if (len < 126) return Buffer.concat([Buffer.from([0x81, len]), payload]);
  if (len < 65536) {
    const hdr = Buffer.alloc(4);
    hdr[0] = 0x81;
    hdr[1] = 126;
    hdr.writeUInt16BE(len, 2);
    return Buffer.concat([hdr, payload]);
  }
  const hdr = Buffer.alloc(10);
  hdr[0] = 0x81;
  hdr[1] = 127;
  hdr.writeBigUInt64BE(BigInt(len), 2);
  return Buffer.concat([hdr, payload]);
}

function decodeFrames(buf, onText, onClose) {
  let offset = 0;
  while (offset + 2 <= buf.length) {
    const opcode = buf[offset] & 0x0f;
    const masked = (buf[offset + 1] & 0x80) !== 0;
    let len = buf[offset + 1] & 0x7f;
    let pos = offset + 2;
    if (len === 126) {
      if (pos + 2 > buf.length) break;
      len = buf.readUInt16BE(pos);
      pos += 2;
    } else if (len === 127) {
      if (pos + 8 > buf.length) break;
      len = Number(buf.readBigUInt64BE(pos));
      pos += 8;
    }
    const maskLen = masked ? 4 : 0;
    if (pos + maskLen + len > buf.length) break;
    const payload = Buffer.from(buf.subarray(pos + maskLen, pos + maskLen + len));
    if (masked) {
      const mask = buf.subarray(pos, pos + 4);
      for (let i = 0; i < payload.length; i++) payload[i] ^= mask[i % 4];
    }
    offset = pos + maskLen + len;
    if (opcode === 1) onText(payload.toString("utf8"));
    if (opcode === 8) onClose?.();
  }
  return buf.subarray(offset);
}

const SERVER_CARDS = ["AP Lang practice", "TrueNAS homelab upkeep", "Tempus AI developments"];
const FALLBACK_CARDS = [
  "Find flights for a trip",
  "Sleep coaching",
  "Weekly meal plan",
  "Email monitor",
  "Weekly finances update",
];

function startMockCdp() {
  const stats = { reloads: 0, scheduledClicks: 0, homeClicks: 0, cachedOrder: null, lastCards: [] };
  let scripts = new Map();
  let nextScriptId = 1;
  let origin = 1;
  let route = "home";
  let ctx = null;
  const bootPage = () => {
    origin += 1;
    route = "home";
    stats.cachedOrder = null;
    const win = {
      Date,
      performance: { now: () => 50000 + origin * 10, timeOrigin: origin },
      Math: Object.create(Math),
      document: {
        documentElement: { dataset: { theme: "dark" } },
        body: { innerText: "" },
        fonts: { status: "loaded" },
        images: [],
        activeElement: null,
        head: { append() {} },
        getElementById: () => null,
        createElement: () => ({ id: "", textContent: "" }),
        querySelector: () => null,
        querySelectorAll: () => [],
      },
      MessageEvent: class { constructor(type, init) { this.type = type; this.data = init?.data; } },
      dispatchEvent() {},
      getComputedStyle: () => ({ fontSize: "16px" }),
      innerWidth: 1280,
      innerHeight: 832,
      __r1dom: 0,
    };
    win.window = win;
    ctx = vm.createContext(win);
    for (const src of scripts.values()) vm.runInContext(src, ctx);
    const computeCards = () => {
      if (!stats.cachedOrder) {
        const arr = FALLBACK_CARDS.slice();
        for (let k = 0; k < 13; k++) ctx.Math.random();
        for (let i = 0; i < arr.length; i++) {
          const j = i + Math.floor(ctx.Math.random() * (arr.length - i));
          [arr[i], arr[j]] = [arr[j], arr[i]];
        }
        stats.cachedOrder = [...SERVER_CARDS, ...arr.slice(0, 3)];
      }
      stats.lastCards = stats.cachedOrder;
      return stats.cachedOrder;
    };
    const makeBtn = (label, x, y, w, h, titleText) => ({
      tagName: "BUTTON",
      offsetParent: {},
      children: [],
      textContent: label,
      innerText: label,
      getAttribute: (k) => (k === "aria-label" ? label : null),
      getBoundingClientRect: () => ({ x, y, width: w, height: h, left: x, top: y, right: x + w, bottom: y + h }),
      querySelectorAll: () => (titleText ? [{ children: [], textContent: titleText }] : []),
    });
    win.document.querySelector = (sel) => {
      if (sel === ".ProseMirror") return route === "home" ? {} : null;
      if (sel === "nav[aria-label='App navigation']") return {};
      return null;
    };
    win.document.querySelectorAll = (sel) => {
      if (sel === "nav [data-thread-title]") return [{}, {}, {}];
      if (sel.includes("button")) {
        const nav = [makeBtn("Home", 8, 51, 36, 36), makeBtn("Scheduled", 8, 139, 36, 36)];
        if (route === "scheduled") {
          const cards = computeCards().map((title, idx) => makeBtn(title, 441 + (idx % 2) * 379, 325 + Math.floor(idx / 2) * 142, 359, 122, title));
          return [...nav, ...cards];
        }
        return nav;
      }
      return [];
    };
    Object.defineProperty(win.document.body, "innerText", {
      get: () => (route === "scheduled" ? "Scheduled\n" + computeCards().join("\n") : "Home"),
    });
  };
  bootPage();

  let serverUrl = "";
  const server = http.createServer((req, res) => {
    if (req.url === "/json") {
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify([{ type: "page", url: "app://-/index.html", webSocketDebuggerUrl: serverUrl.replace("http", "ws") + "/ws" }]));
      return;
    }
    res.writeHead(404);
    res.end();
  });
  const sockets = new Set();
  server.on("upgrade", (req, socket) => {
    sockets.add(socket);
    socket.on("error", () => {});
    socket.on("close", () => sockets.delete(socket));
    const key = req.headers["sec-websocket-key"];
    const accept = crypto.createHash("sha1").update(key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest("base64");
    socket.write(
      "HTTP/1.1 101 Switching Protocols\r\n" +
      "Upgrade: websocket\r\n" +
      "Connection: Upgrade\r\n" +
      `Sec-WebSocket-Accept: ${accept}\r\n\r\n`,
    );
    let pending = Buffer.alloc(0);
    socket.on("data", (chunk) => {
      pending = Buffer.concat([pending, chunk]);
      pending = decodeFrames(pending, (msg) => {
        const { id, method, params } = JSON.parse(msg);
        let result = {};
        if (method === "Page.addScriptToEvaluateOnNewDocument") {
          const sid = String(nextScriptId++);
          scripts.set(sid, params.source);
          result = { identifier: sid };
        } else if (method === "Page.removeScriptToEvaluateOnNewDocument") {
          scripts.delete(params.identifier);
        } else if (method === "Page.reload") {
          stats.reloads += 1;
          bootPage();
        } else if (method === "Runtime.evaluate") {
          if (params.expression.includes("spec.js") || params.expression.includes("nodes")) {
            result = { result: { value: JSON.stringify({ nodes: [], texts: [] }) } };
          } else if (params.expression.includes("owner")) {
            result = { result: { value: [] } };
          } else if (params.expression.includes("getAnimations")) {
            result = { result: { value: undefined } };
          } else if (params.expression.includes("MutationObserver")) {
            result = { result: { value: undefined } };
          } else if (params.expression.includes("document.fonts.status")) {
            result = { result: { value: [10000, true] } };
          } else if (params.expression.includes("querySelectorAll(\"button,a[href]")) {
            result = { result: { value: "[]" } };
          } else if (params.expression.includes("RELOAD_SVG") || params.expression.includes("svg")) {
            result = { result: { value: [] } };
          } else {
            try {
              const value = vm.runInContext(params.expression, ctx);
              result = { result: { value } };
            } catch (err) {
              socket.write(encodeFrame(JSON.stringify({ id, result: { exceptionDetails: { text: err.message } } })));
              return;
            }
          }
        } else if (method === "Input.dispatchMouseEvent") {
          if (params.type === "mousePressed") {
            if (params.y > 120 && params.y < 180) {
              route = "scheduled";
              stats.scheduledClicks += 1;
            } else if (params.y > 40 && params.y < 100) {
              route = "home";
              stats.homeClicks += 1;
            }
          }
        } else if (method === "Page.captureScreenshot") {
          result = { result: { data: Buffer.from("89504e470d0a1a0a", "hex").toString("base64") } }.result;
        }
        socket.write(encodeFrame(JSON.stringify({ id, result })));
      }, () => {
        if (!socket.destroyed) socket.end(Buffer.from([0x88, 0x00]));
      });
    });
  });

  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => {
      serverUrl = `http://127.0.0.1:${server.address().port}`;
      resolve({ url: serverUrl, stats, close: () => new Promise((r) => { for (const s of sockets) s.destroy(); server.closeAllConnections?.(); server.close(r); }), resetStats: () => { stats.reloads = 0; stats.scheduledClicks = 0; stats.homeClicks = 0; scripts = new Map(); } });
    });
  });
}

const runAsync = (cmd, args, env) => new Promise((resolve) => {
  const child = spawn(cmd, args, { env: { ...process.env, ...env }, stdio: ["ignore", "pipe", "pipe"] });
  let stdout = "", stderr = "";
  child.stdout.on("data", (d) => { stdout += d; });
  child.stderr.on("data", (d) => { stderr += d; });
  child.on("close", (status) => resolve({ status, stdout, stderr }));
});

try {
  const linkRoot = path.join(tmpDir, "repo-link");
  fs.symlinkSync(repoRoot, linkRoot);
  const symlinkRun = spawnSync(
    process.execPath,
    [path.join(linkRoot, "tools", "route1", "capture.mjs"), "nonexistent", "dark", "1280", "832"],
    { encoding: "utf8" },
  );
  assert.notEqual(symlinkRun.status, 0);
  assert.match(symlinkRun.stderr, /unknown screen nonexistent/);

  const mock = await startMockCdp();
  const outDir = path.join(tmpDir, "out");
  try {
    mock.resetStats();
    const okRun = await runAsync(
      process.execPath,
      [path.join(linkRoot, "tools", "route1", "capture.mjs"), "automations", "dark", "1280", "832"],
      {
        R1_APP_CDP: mock.url,
        R1_OUT: outDir,
        R1_AUTOMATIONS_FALLBACK: wanted.join("|"),
        R1_SHUFFLE_SEED: "42",
        R1_AUTOMATIONS_MAX_RELOADS: "400",
      },
    );
    assert.equal(okRun.status, 0, okRun.stderr);
    assert.equal(okRun.stdout.trim(), path.join(outDir, "automations", "dark@1280x832.png"));
    assert.deepEqual(mock.stats.lastCards.slice(3), wanted);
    assert.equal(mock.stats.homeClicks, 0);
    assert.ok(mock.stats.reloads >= 2);
    for (const ext of [".png", ".spec.json", ".controls.json"]) {
      assert.ok(fs.existsSync(path.join(outDir, "automations", `dark@1280x832${ext}`)));
    }

    mock.resetStats();
    const failRun = await runAsync(
      process.execPath,
      [path.join(linkRoot, "tools", "route1", "capture.mjs"), "automations", "dark", "1280", "832"],
      {
        R1_APP_CDP: mock.url,
        R1_OUT: path.join(tmpDir, "out-fail"),
        R1_AUTOMATIONS_FALLBACK: wanted.join("|"),
        R1_SHUFFLE_SEED: "42",
        R1_AUTOMATIONS_MAX_RELOADS: "0",
      },
    );
    assert.notEqual(failRun.status, 0);
    assert.match(failRun.stderr, /after 0 reloads/);
  } finally {
    await mock.close();
  }
} finally {
  fs.rmSync(tmpDir, { recursive: true, force: true });
}
console.log("automations fallback order: parser, matcher, symlink entry, and reload-with-seed fix verified");
