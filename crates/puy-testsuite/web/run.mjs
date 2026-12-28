// Runs one case with the browser runtime in Node (`check-web`; docs/design/testing.md 3.12) and
// writes what happened as one line of JSON to standard output:
//
//   { "exitCode": 0, "report": "", "fatal": null, "stdout": ["line\n", …], "stderr": […] }
//
// `stdout` and `stderr` are the texts the glue handed to `onStdout` / `onStderr`, one per call,
// so that `check-web` sees that they come line by line. `fatal` is the text of a fatal error of
// the runtime (the run was rejected), else null.
//
// Usage:
//   node run.mjs <puy.js> <runtime.wasm> <case.puyc> [--arg <argument>]… [--stdin <file>]
//                [--memory-limit <bytes>] [--unpacker <puy-stub.wasm>] [--unpack-limit <bytes>]
//   node run.mjs --self-test <puy.js> <runtime.wasm> <program.puyc>
//
// `--self-test` checks the glue itself: the names of its imports against those of the runtime,
// the exports it calls, the default sinks (`console.log` / `console.error`), that the option
// `files` is refused by a runtime without a file system, that a `network`, a `clock`, a `stdin` or a
// canvas that is not one is refused, and that `run.signal` refuses a name that is not one.
//
// The runner is split into the same sections as the glue (docs/spec/web.md 2). A section is an
// object with `setup(ctx)`, which may start what its cases talk to (a server) and returns options
// to add to those of `start`, and `teardown()`; `started(run, ctx)`, if it has one, gets the
// promise `start` returned and may drive the program while it runs (the runner waits for the
// promise it returns). An item adds lines only inside its own section. A section that gives the
// option `network` adds its items to `ctx.network`, so that the sections do not replace each
// other's (as with `ctx.env`).

import { readFile } from "node:fs/promises";
import http from "node:http";
import net from "node:net";
import { Duplex } from "node:stream";
import { pathToFileURL } from "node:url";

// ---- core ----
// The name of the case of the payload (`web_sockets_page.puyc` -> `sockets_page`).
function caseName(ctx) {
  return ctx.payload.replace(/^.*[\\/]/, "").replace(/\.puyc$/, "").replace(/^web_/, "");
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// Resolves once the program has written the line `line` (without its "\n"); fails if the
// program ends without it, so that the case fails at once instead of timing out.
async function untilLine(ctx, line) {
  while (!ctx.stdout.includes(`${line}\n`)) {
    if (ctx.ended) {
      throw new Error(`the program ended without writing the line ${JSON.stringify(line)}`);
    }
    await sleep(5);
  }
}

// Adds the items `items` to the option `network` of the case.
function addNetwork(ctx, items) {
  ctx.network = { ...ctx.network, ...items };
  return { network: ctx.network };
}

const core = {
  async setup(ctx) {
    const options = { args: ctx.args };
    if (ctx.stdin !== undefined) {
      options.stdin = await readFile(ctx.stdin);
    }
    if (ctx.memoryLimit !== undefined) {
      options.memoryLimit = ctx.memoryLimit;
    }
    // The output of `puy build --compress` (docs/spec/web.md 4.7)
    if (ctx.unpacker !== undefined) {
      options.unpacker = await readFile(ctx.unpacker);
    }
    if (ctx.unpackLimit !== undefined) {
      options.unpackLimit = ctx.unpackLimit;
    }
    return options;
  },
  async teardown() {},
};
// ---- end core ----

// ---- fetch (M6-55) ----
// A local HTTP server for the cases of `THTTPClient` (tests/web/http_*.pas), whose URL the
// program reads from the environment variable PUY_TEST_HTTP. The routes:
//
//   /text            200, "hello\n", X-Test: a, X-Utf8: é
//   /echo            the method, the headers the cases look at and the body, one per line
//   /stream          "part1\n", then "part2\n" once /release was asked for
//   /release         lets /stream go on (204)
//   /redirect        302 to /text
//   /no-location     302 without Location, with a body
//   /status/<n>      the status n
//   /big, /big-chunked  100 bytes, with and without Content-Length
//   /hang            never answers; /aborted counts those the client gave up
//   /slow-body       the head and "a", then nothing more (/aborted counts it given up too)
//   /broken          the head and "a", then the connection is cut
//   /events          server-sent events
//   /rpc             the RPC of Puy.Net.HttpRpc (CBOR): `echo` answers with the body, `fail`
//                    with an error, a notification with 204

// The CBOR value at `at` of `bytes` (what the envelopes use): [value, next offset].
function cborRead(bytes, at) {
  const head = bytes[at++];
  const major = head >> 5;
  const info = head & 31;
  let n = info;
  if (info === 24) {
    n = bytes[at++];
  } else if (info === 25) {
    n = (bytes[at] << 8) | bytes[at + 1];
    at += 2;
  } else if (info === 26) {
    n = new DataView(bytes.buffer, bytes.byteOffset + at, 4).getUint32(0);
    at += 4;
  } else if (info === 27) {
    n = Number(new DataView(bytes.buffer, bytes.byteOffset + at, 8).getBigUint64(0));
    at += 8;
  }
  switch (major) {
    case 0:
      return [n, at];
    case 1:
      return [-1 - n, at];
    case 2:
      return [bytes.slice(at, at + n), at + n];
    case 3:
      return [new TextDecoder().decode(bytes.subarray(at, at + n)), at + n];
    case 4: {
      const items = [];
      for (let i = 0; info === 31 ? bytes[at] !== 0xff : i < n; i++) {
        let v;
        [v, at] = cborRead(bytes, at);
        items.push(v);
      }
      return [items, info === 31 ? at + 1 : at];
    }
    case 5: {
      const map = {};
      for (let i = 0; info === 31 ? bytes[at] !== 0xff : i < n; i++) {
        let k;
        let v;
        [k, at] = cborRead(bytes, at);
        [v, at] = cborRead(bytes, at);
        map[k] = v;
      }
      return [map, info === 31 ? at + 1 : at];
    }
    default:
      return [info === 21 ? true : info === 20 ? false : null, at];
  }
}

// The head of a CBOR item of `major` with the length or value `n` (under 65536).
function cborHead(major, n) {
  if (n < 24) {
    return [(major << 5) | n];
  }
  if (n < 256) {
    return [(major << 5) | 24, n];
  }
  return [(major << 5) | 25, n >> 8, n & 255];
}

function cborText(t) {
  const b = new TextEncoder().encode(t);
  return [...cborHead(3, b.length), ...b];
}

// An envelope (an indefinite map, as TCbor writes it) of the keys and values given.
function cborEnvelope(fields) {
  const out = [0xbf];
  for (const [key, value] of fields) {
    out.push(...cborText(key));
    if (typeof value === "number") {
      out.push(...cborHead(0, value));
    } else if (typeof value === "string") {
      out.push(...cborText(value));
    } else {
      out.push(...cborHead(2, value.length), ...value);
    }
  }
  out.push(0xff);
  return Buffer.from(out);
}

async function readBody(req) {
  const parts = [];
  for await (const part of req) {
    parts.push(part);
  }
  return Buffer.concat(parts);
}

function startHttpServer() {
  let release = null;
  let released = false;
  let aborted = 0;
  const handlers = {
    "/text": (req, res) => {
      res.writeHead(200, {
        "Content-Type": "text/plain; charset=utf-8",
        "Content-Length": "6",
        "X-Test": "a",
        "X-Utf8": "é",
      });
      res.end("hello\n");
    },
    "/echo": async (req, res) => {
      const body = await readBody(req);
      const lines = [`method ${req.method}`];
      for (const name of ["accept", "content-type", "authorization", "x-custom", "cookie", "proxy-authorization"]) {
        if (req.headers[name] !== undefined) {
          // Node gives the bytes of a value one character each: read them as UTF-8
          lines.push(`${name}: ${Buffer.from(req.headers[name], "latin1").toString("utf-8")}`);
        }
      }
      // The User-Agent is the host's own, not the client's (nor "mine" of a case)
      const agent = req.headers["user-agent"] ?? "";
      lines.push(`user-agent: ${agent.startsWith("Puy/") || agent === "mine" ? agent : "other"}`);
      lines.push(`body ${body.toString("utf-8")}`);
      res.writeHead(200, { "Content-Type": "text/plain" });
      res.end(lines.join("\n") + "\n");
    },
    "/stream": (req, res) => {
      res.writeHead(200, { "Content-Type": "text/plain" });
      res.write("part1\n");
      const finish = () => res.end("part2\n");
      if (released) {
        finish();
      } else {
        release = finish;
      }
    },
    "/release": (req, res) => {
      released = true;
      release?.();
      res.writeHead(204);
      res.end();
    },
    "/redirect": (req, res) => {
      res.writeHead(302, { Location: "/text" });
      res.end();
    },
    "/no-location": (req, res) => {
      res.writeHead(302, { "Content-Type": "text/plain" });
      res.end("stay\n");
    },
    "/big": (req, res) => {
      res.writeHead(200, { "Content-Length": "100" });
      res.end("x".repeat(100));
    },
    "/big-chunked": (req, res) => {
      res.writeHead(200);
      res.write("x".repeat(50));
      res.end("x".repeat(50));
    },
    "/hang": (req, res) => {
      res.on("close", () => {
        if (!res.writableEnded) {
          aborted++;
        }
      });
    },
    "/aborted": (req, res) => {
      res.writeHead(200, { "Content-Type": "text/plain" });
      res.end(String(aborted));
    },
    "/slow-body": (req, res) => {
      res.on("close", () => {
        if (!res.writableEnded) {
          aborted++;
        }
      });
      res.writeHead(200, { "Content-Type": "text/plain" });
      res.write("a");
    },
    "/broken": (req, res) => {
      res.writeHead(200, { "Content-Type": "text/plain" });
      res.write("a");
      setTimeout(() => res.destroy(), 20);
    },
    "/events": (req, res) => {
      res.writeHead(200, { "Content-Type": "text/event-stream" });
      res.write("data: one\n\n");
      setTimeout(() => res.end("event: tick\ndata: two\n\n"), 20);
    },
    "/rpc": async (req, res) => {
      const [env] = cborRead(await readBody(req), 0);
      if (env.kind === 2) {
        res.writeHead(204);
        res.end();
        return;
      }
      const answer =
        env.method === "echo"
          ? cborEnvelope([["kind", 3], ["body", env.body]])
          : cborEnvelope([["kind", 4], ["class", "EBoom"], ["message", `no ${env.method}`]]);
      res.writeHead(200, { "Content-Type": "application/cbor" });
      res.end(answer);
    },
  };
  const server = http.createServer((req, res) => {
    const path = new URL(req.url, "http://localhost").pathname;
    const status = /^\/status\/(\d+)$/.exec(path);
    if (status) {
      res.writeHead(Number(status[1]), { "Content-Type": "text/plain" });
      res.end(`status ${status[1]}\n`);
      return;
    }
    const handler = handlers[path];
    if (handler === undefined) {
      res.writeHead(404);
      res.end();
      return;
    }
    Promise.resolve(handler(req, res)).catch(() => res.destroy());
  });
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => resolve(server));
  });
}

// `network.fetch` of the case fetch_override (docs/spec/web.md 4.10): answers with what it got of
// the Request the glue built; /not-a-response gives a string, /reject rejects.
async function fakeFetch(request) {
  const url = new URL(request.url);
  if (url.pathname === "/not-a-response") {
    return "not a response";
  }
  if (url.pathname === "/reject") {
    throw new Error("refused by the runner");
  }
  const lines = [`${request.method} ${request.url}`];
  for (const [name, value] of [...request.headers].sort()) {
    // A header value is a byte string: its bytes are UTF-8
    lines.push(`${name}: ${Buffer.from(value, "latin1").toString("utf-8")}`);
  }
  lines.push(`redirect ${request.redirect}, credentials ${request.credentials}`);
  lines.push(`body ${await request.text()}`);
  return new Response(`${lines.join("\n")}\n`, {
    status: 201,
    statusText: "Made",
    headers: { "Content-Type": "text/plain", "X-Fake": "yes" },
  });
}

const fetchSection = {
  server: null,
  async setup(ctx) {
    this.server = await startHttpServer();
    // Kept in ctx.env as well, so that another section adding variables keeps this one
    ctx.env = { ...ctx.env, PUY_TEST_HTTP: `http://127.0.0.1:${this.server.address().port}` };
    const options = { env: ctx.env };
    if (caseName(ctx) === "fetch_override") {
      Object.assign(options, addNetwork(ctx, { fetch: fakeFetch }));
    }
    return options;
  },
  async teardown() {
    if (this.server !== null) {
      this.server.closeAllConnections();
      await new Promise((resolve) => this.server.close(resolve));
      this.server = null;
    }
  },
};
// ---- end fetch ----

// ---- websocket (M6-56) ----
// The cases of the WebSocket client read the URL of the native server `check-web` runs
// (crates/puy-testsuite/web/websocket_server.pas) from their environment. A section adds its
// variables to `ctx.env`, so that the sections do not replace each other's.
//
// The case websocket_override gets `network.webSocket` of FakeSocket (docs/spec/web.md 4.10).

// A socket of `network.webSocket` without a server: it opens with the first subprotocol asked
// for, answers each message with the URL it was made for and the message, and closes with the
// code and the reason it is given.
class FakeSocket extends EventTarget {
  constructor(url, protocols) {
    super();
    this.url = url;
    this.protocol = protocols[0] ?? "";
    this.binaryType = "blob";
    this.bufferedAmount = 0;
    this.readyState = 0;
    setTimeout(() => {
      this.readyState = 1;
      this.dispatchEvent(new Event("open"));
    }, 0);
  }

  send(data) {
    // A binary message comes back with a 0 after it
    const bytes = ArrayBuffer.isView(data) ? data : new Uint8Array(data);
    const answer = typeof data === "string" ? `${this.url}: ${data}` : new Uint8Array([...bytes, 0]).buffer;
    setTimeout(() => this.dispatchEvent(Object.assign(new Event("message"), { data: answer })), 0);
  }

  close(code, reason) {
    this.readyState = 3;
    setTimeout(
      () => this.dispatchEvent(Object.assign(new Event("close"), { code: code ?? 1005, reason: reason ?? "", wasClean: true })),
      0,
    );
  }
}

function fakeWebSocket(url, protocols) {
  return new URL(url).pathname === "/not-a-socket" ? {} : new FakeSocket(url, protocols);
}

const websocketSection = {
  async setup(ctx) {
    const options = {};
    if (caseName(ctx) === "websocket_override") {
      Object.assign(options, addNetwork(ctx, { webSocket: fakeWebSocket }));
    }
    const url = process.env.PUY_TEST_WEBSOCKET_URL;
    if (!url) {
      return options;
    }
    ctx.env = { ...(ctx.env ?? {}), PUY_TEST_WEBSOCKET_URL: url };
    return { ...options, env: ctx.env };
  },
  async teardown() {},
};
// ---- end websocket ----

// ---- call (M6-57) ----
// The cases of the calls from JavaScript (tests/web/call_*.pas) are driven by the script of the
// same name below: it calls the functions the program exposes with `run.call` while the program
// runs, and hands what it sees to the program's function `print`, which writes it to standard
// output (so that it is compared with the case's `.out`, in the order of the program's output).

const CALL_SCRIPTS = {
  // Values both ways, byte arrays, exceptions, a call for each task, and Stop
  async call_values(run) {
    const print = (text) => run.call("print", text);
    await print(`add: ${await run.call("add", 1, 2)}`);
    const echoed = await run.call("echo", "é😀", true, null, 1.5, [1, { a: [2] }], undefined);
    await print(`echo: ${JSON.stringify(echoed)}`);
    await print(`print returns: ${await run.call("print", "nothing")}`);
    const reversed = await run.call("reverse", new Uint8Array([1, 2, 255]));
    await print(`reverse: ${reversed instanceof Uint8Array} ${[...reversed]}`);
    // Node's Buffer is a Uint8Array (with a toJSON of its own)
    const buffer = await run.call("reverse", Buffer.from([4, 5]));
    await print(`reverse Buffer: ${buffer instanceof Uint8Array} ${[...buffer]}`);
    const nested = await run.call("describe", { data: new Uint8Array([0, 7]), list: [new Uint8Array(0)] });
    await print(`describe: ${nested.text}`);
    await print(`describe bytes: ${nested.bytes instanceof Uint8Array} ${[...nested.bytes]}`);
    for (const name of ["fail", "missing"]) {
      try {
        await run.call(name);
        await print(`${name}: resolved`);
      } catch (e) {
        await print(`${name}: ${e instanceof Error} ${e.name} ${e.className} ${e.message}`);
      }
    }
    for (const [what, args] of [
      ["name", [1]],
      ["view", ["echo", new Uint16Array(1)]],
      ["buffer", ["echo", new ArrayBuffer(1)]],
      ["key", ["echo", { "\0": 1 }]],
    ]) {
      try {
        await run.call(...args);
        await print(`${what}: resolved`);
      } catch (e) {
        await print(`${what}: ${e.name} ${e.message}`);
      }
    }
    // `wait` returns only after `release` was called: each call runs in a task of its own
    const waiting = run.call("wait");
    await print(`release: ${await run.call("release", "go")}`);
    await print(`wait: ${await waiting}`);
    // The program writes that it stops: a call after Stop waits for another Run
    await run.call("stop");
    await run;
    // A later macrotask: the glue runs nothing more once the program ended (a run it had
    // scheduled before the end does not come), and the call is rejected (not printed)
    await new Promise((resolve) => setTimeout(resolve, 0));
    const late = await run.call("print", "late").then(
      () => "resolved",
      (e) => e.message,
    );
    if (late !== "puy: the program has ended") {
      throw new Error(`a call after the end: ${late}`);
    }
  },

  // Run canceled while a call runs: the call is rejected, then a second Run takes the calls
  async call_cancel(run) {
    const hanging = run.call("hang").then(
      () => "resolved",
      (e) => `${e.className} ${e.message}`,
    );
    const outcome = await hanging;
    await run.call("print", `hang: ${outcome}`);
    await run.call("stop");
  },
};

const callSection = {
  async setup(ctx) {
    return {};
  },
  started(run, ctx) {
    return CALL_SCRIPTS[caseName(ctx)]?.(run);
  },
  async teardown() {},
};
// ---- end call ----

// ---- sqlite (M6-59) ----
const sqliteSection = {
  async setup(ctx) {
    return {};
  },
  async teardown() {},
};
// ---- end sqlite ----

// ---- serve (M6-109) ----
// The cases serve_* run with the network inside the page (`network.loopback`; docs/spec/web.md
// 6.2). The driver of a case in SERVE_SCRIPTS sends it requests with `run.network.fetch`
// (docs/spec/web.md 3.7).

// The text of a response: its status, the headers the driver looks at (a value is a byte
// string: its bytes are UTF-8) and its body.
async function describeResponse(response) {
  const utf8 = (value) => new TextDecoder().decode(Uint8Array.from(value, (c) => c.charCodeAt(0)));
  const headers = ["content-type", "content-length", "x-answer"]
    .filter((name) => response.headers.has(name))
    .map((name) => `${name}=${utf8(response.headers.get(name))}`);
  return `${response.status} [${headers.join(", ")}] ${JSON.stringify(await response.text())}`;
}

const SERVE_SCRIPTS = {
  async serve_receiver(run) {
    const lines = [];
    const url = (path) => `http://localhost:8080${path}`;
    // The server takes requests once it runs: until then the port answers 503
    for (let i = 0; ; i++) {
      const response = await run.network.fetch(8080, url("/echo"));
      if (response.status !== 503) {
        await response.body?.cancel();
        break;
      }
      if (i === 500) {
        throw new Error("the server of the case did not start");
      }
      await sleep(10);
    }
    lines.push(`GET: ${await describeResponse(
      await run.network.fetch(8080, url("/echo?q=1"), { headers: { "X-Test": "a" } }),
    )}`);
    // A body of two pieces, as a stream
    const pieces = new ReadableStream({
      start(controller) {
        controller.enqueue(new TextEncoder().encode("part1,"));
        controller.enqueue(new TextEncoder().encode("part2"));
        controller.close();
      },
    });
    lines.push(`POST: ${await describeResponse(
      await run.network.fetch(8080, url("/echo"), { method: "POST", body: pieces, duplex: "half" }),
    )}`);
    lines.push(`HEAD: ${await describeResponse(await run.network.fetch(8080, url("/echo"), { method: "HEAD" }))}`);
    lines.push(`empty: ${await describeResponse(await run.network.fetch(8080, url("/empty")))}`);
    // The pieces of a body come one at a time
    const piecewise = await run.network.fetch(8080, new Request(url("/pieces")));
    const reader = piecewise.body.getReader();
    const got = [];
    for (;;) {
      const { done, value } = await reader.read();
      if (done) {
        break;
      }
      got.push(new TextDecoder().decode(value));
    }
    lines.push(`pieces: ${piecewise.status} ${JSON.stringify(got)}`);
    lines.push(`events: ${await describeResponse(await run.network.fetch(8080, url("/events")))}`);
    lines.push(`missing: ${await describeResponse(await run.network.fetch(8080, url("/missing")))}`);
    lines.push(`upgrade: ${await describeResponse(
      await run.network.fetch(8080, url("/ws"), {
        headers: {
          Connection: "Upgrade",
          Upgrade: "websocket",
          "Sec-WebSocket-Version": "13",
          "Sec-WebSocket-Key": "dGhlIHNhbXBsZSBub25jZQ==",
        },
      }),
    )}`);
    lines.push(`other port: ${await describeResponse(await run.network.fetch(8081, url("/echo")))}`);
    for (const [what, args] of [
      ["port", [0, url("/")]],
      ["url", [8080, "not a url"]],
    ]) {
      const outcome = await run.network.fetch(...args).then(
        () => "resolved",
        (e) => `${e.name}`,
      );
      lines.push(`bad ${what}: ${outcome}`);
    }
    // A stream open at the shutdown ends; later requests are answered 503
    const slow = await run.network.fetch(8080, url("/slow"));
    const slowReader = slow.body.getReader();
    const first = await slowReader.read();
    lines.push(`slow: ${slow.status} ${JSON.stringify(new TextDecoder().decode(first.value))}`);
    lines.push(`stop: ${await describeResponse(await run.network.fetch(8080, url("/stop")))}`);
    let rest = "";
    try {
      for (;;) {
        const { done, value } = await slowReader.read();
        if (done) {
          break;
        }
        rest += new TextDecoder().decode(value);
      }
      lines.push(`slow after the shutdown: ended ${JSON.stringify(rest)}`);
    } catch (e) {
      lines.push(`slow after the shutdown: ${e.message}`);
    }
    for (let i = 0; ; i++) {
      const response = await run.network.fetch(8080, url("/echo"));
      if (response.status === 503) {
        lines.push(`after the shutdown: ${await describeResponse(response)}`);
        break;
      }
      await response.body?.cancel();
      if (i === 500) {
        throw new Error("the server of the case did not stop");
      }
      await sleep(10);
    }
    const reported = await run.network.fetch(8090, "http://localhost:8090/", {
      method: "POST",
      body: lines.map((line) => `${line}\n`).join(""),
    });
    if (reported.status !== 204) {
      throw new Error(`the report was answered ${reported.status}`);
    }
    await run;
    lines.length = 0;
    // After the end of the program, every port answers 503
    const late = await run.network.fetch(8090, "http://localhost:8090/");
    if (late.status !== 503) {
      throw new Error(`a request after the end was answered ${late.status}`);
    }
  },
};

const serveSection = {
  async setup(ctx) {
    return caseName(ctx).startsWith("serve_") ? addNetwork(ctx, { loopback: true }) : {};
  },
  started(run, ctx) {
    return SERVE_SCRIPTS[caseName(ctx)]?.(run);
  },
  async teardown() {},
};
// ---- end serve ----

// ---- sockets (M6-109) ----
// The cases sockets_* (docs/spec/web.md 6.2): sockets_page has the network inside the page only;
// sockets_connect has `network.connect` to a TCP echo server of the runner, `network.resolve`
// and `network.fetch`, without the network inside the page; sockets_listeners has the network
// inside the page and `network.onListeners`, and its driver talks to the program with
// `run.network.connect`.

// A TCP server that sends back what it gets, and ends when its client ends.
function startEchoServer() {
  const server = net.createServer((socket) => socket.pipe(socket));
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server)));
}

// `network.connect` of the case sockets_connect: every address goes to the echo server, after
// the line `to <address> <port>`; 192.0.2.1 is refused, and 192.0.2.2 gives no streams.
function echoConnect(echoPort) {
  return async ({ address, port }) => {
    if (address === "192.0.2.1") {
      throw new Error("refused by the runner");
    }
    if (address === "192.0.2.2") {
      return "no streams";
    }
    const socket = net.connect({ host: "127.0.0.1", port: echoPort });
    await new Promise((resolve, reject) => {
      socket.once("connect", resolve);
      socket.once("error", reject);
    });
    socket.write(`to ${address} ${port}\n`);
    return Duplex.toWeb(socket);
  };
}

// `network.resolve` of the case sockets_connect.
async function fakeResolve(name) {
  switch (name) {
    case "echo.test":
      return ["192.0.2.10"];
    case "none.test":
      return [];
    case "bad.test":
      return "192.0.2.10";
    default:
      throw new Error(`unknown name ${name}`);
  }
}

// All the bytes of a readable stream, as text.
async function readText(readable) {
  const parts = [];
  for await (const part of readable) {
    parts.push(part);
  }
  return Buffer.concat(parts).toString("utf-8");
}

// Writes `text` to a writable stream and closes it.
async function writeText(writable, text) {
  const writer = writable.getWriter();
  await writer.write(new TextEncoder().encode(text));
  await writer.close();
}

// The listeners `network.onListeners` is told, as text: `port` and `port http` in order.
const listenersText = (listeners) => listeners.map(({ port, http }) => (http ? `${port} http` : `${port}`)).join(", ");

const SOCKETS_SCRIPTS = {
  async sockets_listeners(run, ctx) {
    // Until the server runs
    for (let i = 0; listenersText(ctx.told.at(-1) ?? []) !== "7100, 8080 http"; i++) {
      if (i === 500) {
        throw new Error(`the server of the case did not run: ${JSON.stringify(ctx.told)}`);
      }
      await sleep(10);
    }
    const lines = [`told: ${ctx.told.map((l) => `[${listenersText(l)}]`).join(" ")}`];
    const conn = await run.network.connect(7100);
    await writeText(conn.writable, "hi");
    lines.push(`answer: ${await readText(conn.readable)}`);
    const response = await run.network.fetch(8080, "http://localhost:8080/x");
    lines.push(`fetch: ${response.status} ${await response.text()}`);
    for (const port of [7101, 0]) {
      const outcome = await run.network.connect(port).then(
        () => "connected",
        (e) => `${e.name}: ${e.message}`,
      );
      lines.push(`connect ${port}: ${outcome}`);
    }
    const report = await run.network.connect(7100);
    await writeText(report.writable, lines.map((line) => `${line}\n`).join(""));
    await readText(report.readable);
    await run;
    // After the report the server stops, then the listener closes, then the program ends
    const all = ctx.told.map((l) => `[${listenersText(l)}]`).join(" ");
    if (all !== "[7100] [7100, 8080] [7100, 8080 http] [7100] []") {
      throw new Error(`the listeners told: ${all}`);
    }
    const late = await run.network.connect(7100).then(
      () => "connected",
      (e) => e.message,
    );
    if (late !== "puy: no listener of the page is on port 7100") {
      throw new Error(`a connection after the end: ${late}`);
    }
  },
};

const socketsSection = {
  echo: null,
  async setup(ctx) {
    const name = caseName(ctx);
    if (name === "sockets_page") {
      return addNetwork(ctx, { loopback: true });
    }
    if (name === "sockets_listeners") {
      ctx.told = [];
      return addNetwork(ctx, { loopback: true, onListeners: (listeners) => ctx.told.push(listeners) });
    }
    if (name === "sockets_connect") {
      this.echo = await startEchoServer();
      return addNetwork(ctx, {
        connect: echoConnect(this.echo.address().port),
        resolve: fakeResolve,
        fetch: async (request) => new Response(`fetched ${request.url}`),
      });
    }
    return {};
  },
  started(run, ctx) {
    return SOCKETS_SCRIPTS[caseName(ctx)]?.(run, ctx);
  },
  async teardown() {
    if (this.echo !== null) {
      await new Promise((resolve) => this.echo.close(resolve));
      this.echo = null;
    }
  },
};
// ---- end sockets ----

// ---- clock (M7-8) ----
// The cases of the clock moved by hand (tests/web/clock_*.pas; docs/spec/web.md 4.11) start with
// the option `clock` (the wall clock at 2026-01-01T00:00:00Z), except `clock_not_manual`, and are
// driven by the script of the same name below. A script writes what it does and sees as lines
// `[js] …` of standard output, among the program's, so that the case's `.out` shows the order.

const CLOCK_WALL = Date.parse("2026-01-01T00:00:00Z");

// Writes a line of the driver to the case's standard output.
function clockNote(ctx, text) {
  ctx.stdout.push(`[js] ${text}\n`);
}

// What the clock tells now: its times and the program's next timer.
function clockState(run) {
  return `now ${JSON.stringify(run.clock.now())}, next timer ${run.clock.nextTimer()}`;
}

// How a promise (or a function that throws) came out: "resolved", or the error's name and text.
async function clockOutcome(f) {
  try {
    await f();
    return "resolved";
  } catch (e) {
    return `${e?.name}: ${e?.message}`;
  }
}

const CLOCK_SCRIPTS = {
  // 999 ms do not wake a task sleeping 1 s; 1 ms more wakes it once. The first advance is asked
  // right after `start`: it waits until the program waits, so that the sleep starts at 0
  async clock_notify(run, ctx) {
    clockNote(ctx, "advance(999)");
    await run.clock.advance(999);
    clockNote(ctx, clockState(run));
    clockNote(ctx, "advance(1)");
    await run.clock.advance(1);
    clockNote(ctx, clockState(run));
    await run;
    // After the end, a move does nothing
    await run.clock.advance(5);
    clockNote(ctx, `after the end: ${clockState(run)}`);
  },

  // Setting the wall clock wakes no timer, in either direction; the advance after it does, and
  // the program reads the wall clock set. Times that are not ones are refused.
  async clock_set_wall(run, ctx) {
    await run.clock.setWall(new Date("2030-06-01T00:00:00Z"));
    clockNote(ctx, `setWall(2030-06-01): ${clockState(run)}`);
    await run.clock.setWall(Date.parse("2020-01-01T00:00:00Z"));
    clockNote(ctx, `setWall(2020-01-01): ${clockState(run)}`);
    // Real time passes: nothing wakes
    await sleep(50);
    for (const [what, f] of [
      ["advance(-1)", () => run.clock.advance(-1)],
      ["advance(NaN)", () => run.clock.advance(NaN)],
      ["advance('1')", () => run.clock.advance("1")],
      ["advanceTo(-1)", () => run.clock.advanceTo(-1)],
      ["advance(1e300)", () => run.clock.advance(1e300)],
      ["setWall('x')", () => run.clock.setWall("x")],
      ["setWall(1e300)", () => run.clock.setWall(1e300)],
    ]) {
      clockNote(ctx, `${what}: ${await clockOutcome(f)}`);
    }
    clockNote(ctx, `refused: ${clockState(run)}`);
    clockNote(ctx, "advanceTo(nextTimer())");
    await run.clock.advanceTo(run.clock.nextTimer());
    clockNote(ctx, clockState(run));
  },

  // The grace period after `interrupt` is real time: the task left sleeping in its `finally` is
  // reported when it ends, though the clock never moves.
  async clock_interrupt(run, ctx) {
    // Runs the program until it waits, without moving the clock
    await run.clock.advance(0);
    clockNote(ctx, `waiting: ${clockState(run)}`);
    const from = performance.now();
    run.interrupt();
    await run.catch(() => {});
    clockNote(ctx, `ended after the grace period: ${performance.now() - from >= 190}`);
    clockNote(ctx, clockState(run));
  },

  // The timer of an isolate the root runs in turns is the run's next timer.
  async clock_isolates(run, ctx) {
    await run.clock.advance(0);
    clockNote(ctx, clockState(run));
    clockNote(ctx, "advanceTo(nextTimer())");
    await run.clock.advanceTo(run.clock.nextTimer());
    clockNote(ctx, clockState(run));
  },

  // Without the option `clock`, `run.clock` refuses every method.
  async clock_not_manual(run, ctx) {
    for (const [what, f] of [
      ["advance(1)", () => run.clock.advance(1)],
      ["advanceTo(1)", () => run.clock.advanceTo(1)],
      ["setWall(0)", () => run.clock.setWall(0)],
      ["now()", () => run.clock.now()],
      ["nextTimer()", () => run.clock.nextTimer()],
    ]) {
      clockNote(ctx, `${what}: ${await clockOutcome(f)}`);
    }
  },
};

const clockSection = {
  async setup(ctx) {
    const name = caseName(ctx);
    if (!name.startsWith("clock_") || name === "clock_not_manual") {
      return {};
    }
    return { clock: { wall: CLOCK_WALL } };
  },
  started(run, ctx) {
    return CLOCK_SCRIPTS[caseName(ctx)]?.(run, ctx);
  },
  async teardown() {},
};
// ---- end clock ----

// ---- stdin (M7-9) ----
// The cases of the pipe of standard input (tests/web/stdin_*.pas; docs/spec/web.md 4.2) start
// with the option `stdin: { pipe: true }` (`stdin_limit` with `limit: 4`), except
// `stdin_fixed_*`, and are driven by the script of the same name below. A script writes what it
// does and sees as lines `[js] …` of standard output, among the program's (as the section
// clock's do), and waits for a line of the program before it writes what depends on it.

// Writes a line of the driver to the case's standard output.
function stdinNote(ctx, text) {
  ctx.stdout.push(`[js] ${text}\n`);
}

// How a promise (or a function that throws) came out: "resolved", or the error's name and text.
async function stdinOutcome(f) {
  try {
    await f();
    return "resolved";
  } catch (e) {
    return `${e?.name}: ${e?.message}`;
  }
}

const STDIN_SCRIPTS = {
  // Pieces split in the middle of a line and of a character read as whole lines.
  async stdin_lines(run, ctx) {
    await untilLine(ctx, "ready");
    stdinNote(ctx, 'write "hel"');
    await run.stdin.write("hel");
    // Real time passes: no line without its "\n"
    await sleep(20);
    stdinNote(ctx, 'write "lo\\nwor"');
    await run.stdin.write("lo\nwor");
    await untilLine(ctx, "line: hello (5 chars)");
    const bytes = new TextEncoder().encode("ld \u65e5\u672c\n");
    const cut = bytes.length - 3;
    stdinNote(ctx, 'write the bytes of "ld \u65e5" and the first byte of "\u672c"');
    await run.stdin.write(bytes.subarray(0, cut));
    await sleep(20);
    stdinNote(ctx, 'write the rest of "\u672c" and "\\n"');
    await run.stdin.write(bytes.subarray(cut));
    await untilLine(ctx, "line: world \u65e5\u672c (8 chars)");
    stdinNote(ctx, "close");
    await run.stdin.close();
    await run;
    stdinNote(ctx, `after the end: ${await stdinOutcome(() => run.stdin.write("x"))}`);
  },

  // The other task runs while ReadLn waits; after the close, the program reads the end, and a
  // write is refused.
  async stdin_wait(run, ctx) {
    await untilLine(ctx, "the other task ran while ReadLn waited");
    stdinNote(ctx, 'write "first\\n"');
    await run.stdin.write("first\n");
    await untilLine(ctx, "waiting again");
    stdinNote(ctx, "close");
    await run.stdin.close();
    stdinNote(ctx, `write after the close: ${await stdinOutcome(() => run.stdin.write("x\n"))}`);
    stdinNote(ctx, `close again: ${await stdinOutcome(() => run.stdin.close())}`);
  },

  // A write past the limit waits for the program to read; `write` and `writable` go in order.
  async stdin_limit(run, ctx) {
    await untilLine(ctx, "ready");
    stdinNote(ctx, 'write 26 letters and "\\n" with the limit 4');
    let resolved = false;
    const write = run.stdin.write("abcdefghijklmnopqrstuvwxyz\n").then(() => {
      resolved = true;
    });
    // The program sleeps 1 s before it reads
    await sleep(30);
    stdinNote(ctx, `resolved before the program read: ${resolved}`);
    await untilLine(ctx, "read: abcdefghijklmnopqrstuvwxyz");
    await write;
    stdinNote(ctx, `the write resolved: ${resolved}`);
    stdinNote(ctx, 'pipe "one\\n" and "two\\n" through writable, then write "three\\n" and close');
    const source = new ReadableStream({
      start(controller) {
        controller.enqueue("one\n");
        controller.enqueue(new TextEncoder().encode("two\n"));
        controller.close();
      },
    });
    await source.pipeTo(run.stdin.writable, { preventClose: true });
    await run.stdin.write("three\n");
    await run.stdin.close();
  },

  // The stream TConsole.Input reads the bytes as they come.
  async stdin_bytes(run, ctx) {
    await untilLine(ctx, "ready");
    stdinNote(ctx, "write the bytes 00 01 FF");
    await run.stdin.write(new Uint8Array([0x00, 0x01, 0xff]));
    await untilLine(ctx, "read 3 bytes: 00 01 FF ");
    stdinNote(ctx, 'write the bytes 80 7F and "rest\\n"');
    await run.stdin.write(new Uint8Array([0x80, 0x7f, ...new TextEncoder().encode("rest\n")]));
    await untilLine(ctx, "read 7 bytes: 80 7F 72 65 73 74 0A ");
    stdinNote(ctx, 'write "line\\n" and close');
    await run.stdin.write("line\n");
    await run.stdin.close();
  },

  // The fixed input: `run.stdin` is not a pipe.
  async stdin_fixed_text(run, ctx) {
    stdinNote(ctx, `write: ${await stdinOutcome(() => run.stdin.write("x\n"))}`);
    stdinNote(ctx, `close: ${await stdinOutcome(() => run.stdin.close())}`);
    const writer = run.stdin.writable.getWriter();
    stdinNote(ctx, `writable: ${await stdinOutcome(() => writer.write("x\n"))}`);
  },
};

const stdinSection = {
  async setup(ctx) {
    const name = caseName(ctx);
    if (name === "stdin_fixed_text") {
      return { stdin: "fixed\ntext \u65e5\u672c" };
    }
    if (!name.startsWith("stdin_") || name.startsWith("stdin_fixed_")) {
      return {};
    }
    return { stdin: name === "stdin_limit" ? { pipe: true, limit: 4 } : { pipe: true } };
  },
  started(run, ctx) {
    return STDIN_SCRIPTS[caseName(ctx)]?.(run, ctx);
  },
  async teardown() {},
};
// ---- end stdin ----

// ---- signals (M7-43) ----
// The cases of the signals the page sends (tests/web/signals_*.pas; docs/spec/web.md 4.8) are
// driven by the script of the same name. A script sends a signal once the program has written the
// line that tells it is ready for it.
const SIGNALS_SCRIPTS = {
  async signals_watch(run, ctx) {
    await untilLine(ctx, "ready");
    run.signal("SIGUSR1");
    await untilLine(ctx, "received SIGUSR1");
    // Sent before the program reads any: the second SIGHUP is not queued again
    for (const name of ["SIGWINCH", "SIGHUP", "SIGHUP", "SIGCHLD", "SIGQUIT", "SIGUSR2"]) {
      run.signal(name);
    }
    await untilLine(ctx, "selecting");
    run.signal("SIGTERM");
    await untilLine(ctx, "serving");
    run.interrupt();
    await run;
    // Nothing happens after the end
    run.signal("SIGKILL");
    run.interrupt();
  },

  // The first interrupt goes to the watcher, which goes on; the second ends the program.
  async signals_second_interrupt(run, ctx) {
    await untilLine(ctx, "ready");
    run.interrupt();
    await untilLine(ctx, "ignored SIGINT");
    // Not an interrupt: the watcher takes every SIGINT sent as a signal
    run.signal("SIGINT");
    await untilLine(ctx, "ignored SIGINT again");
    run.interrupt();
  },

  // The third interrupt ends a program that does not end by the second.
  async signals_third_interrupt(run, ctx) {
    await untilLine(ctx, "ready");
    run.interrupt();
    run.interrupt();
    await untilLine(ctx, "cleaning up");
    run.interrupt();
  },

  // The first interrupt of a program that SIGTERM already ends is not for the watcher of SIGINT.
  async signals_interrupt_ending(run, ctx) {
    await untilLine(ctx, "ready");
    run.signal("SIGTERM");
    await untilLine(ctx, "cleaning up");
    run.interrupt();
  },

  // Without a watcher (the program closed it), SIGCHLD and SIGWINCH do nothing.
  async signals_term_unwatched(run, ctx) {
    await untilLine(ctx, "ready");
    run.signal("SIGCHLD");
    run.signal("SIGWINCH");
    await untilLine(ctx, "still running");
    run.signal("SIGTERM");
  },

  async signals_hup_unwatched(run, ctx) {
    await untilLine(ctx, "ready");
    run.signal("SIGHUP");
  },

  async signals_kill(run, ctx) {
    await untilLine(ctx, "ready");
    run.signal("SIGKILL");
  },

  // Sent while the runtime is loaded: it comes when the program starts, before it can watch.
  async signals_before_start(run) {
    run.signal("SIGTERM");
  },

  async signals_isolates(run, ctx) {
    await untilLine(ctx, "ready");
    run.signal("SIGTERM");
  },
};

const signalsSection = {
  async setup() {
    return {};
  },
  started(run, ctx) {
    return SIGNALS_SCRIPTS[caseName(ctx)]?.(run, ctx);
  },
  async teardown() {},
};
// ---- end signals ----

// ---- process (M7-78) ----
// The cases of the child processes (tests/web/process_*.pas; docs/spec/web.md 4.12) give the option
// `process` of the script of the same name. The children are runs of the same program in this
// thread (`threadProcesses`) or fakes. A script writes what it sees as lines `[js] …` of standard
// output, among the program's.
const PROCESS_BUFFER = 65536;

const bytePipe = () => {
  const strategy = () => new ByteLengthQueuingStrategy({ highWaterMark: PROCESS_BUFFER });
  return new TransformStream({}, strategy(), strategy());
};

function processNote(ctx, text) {
  ctx.stdout.push(`[js] ${text}\n`);
}

// Starts each child as a run of its own in this thread, which starts its children the same way.
// `runs` gets every run started.
function threadProcesses(runs = []) {
  const spawn = async (request) => {
    if (!request.self) {
      throw new DOMException("the page has no program of this name", "NotFoundError");
    }
    const { start } = await import(pathToFileURL(ctx.glue).href);
    const [stdout, stderr] = [bytePipe(), bytePipe()];
    const run = start({
      ...request.image,
      args: request.args,
      env: request.env,
      memoryLimit: request.memoryLimit,
      stdin: { pipe: true },
      stdout: stdout.writable,
      stderr: stderr.writable,
      stdoutBuffering: request.stdout === "inherit" ? "line" : "full",
      process: { spawn, table: request.table, pid: request.pid, listeners: request.listeners },
    });
    runs.push(run);
    return {
      stdin: run.stdin.writable,
      stdout: stdout.readable,
      stderr: stderr.readable,
      exited: run.then(
        ({ exitCode, signal }) => (signal === null ? { code: exitCode } : { signal }),
        (e) => ({ code: e.exitCode }),
      ),
      kill: (name) => run.signal(name),
    };
  };
  return { spawn };
}

const textStream = (text) =>
  new ReadableStream({
    start(controller) {
      controller.enqueue(new TextEncoder().encode(text));
      controller.close();
    },
  });

// The fakes of `process_fake`, by the name of the program.
const FAKES = {
  // Only what a child must have
  bare: () => ({ exited: Promise.resolve({ code: 7 }) }),
  // By its number and by its name
  number: () => ({ exited: Promise.resolve({ signal: 1 }) }),
  name: () => ({ exited: Promise.resolve({ signal: "SIGUSR2" }) }),
  request: (r) => {
    const { image, table, env, ...rest } = r;
    const text = JSON.stringify({ ...rest, HELLO: env.HELLO, image: Object.keys(image), table: typeof table.register });
    return { stdout: textStream(`${text}\n`), exited: Promise.resolve({ code: 0 }) };
  },
  lost: () => ({ exited: Promise.reject(new Error("the server went away")) }),
  unknown: () => ({ exited: Promise.resolve({}) }),
  crashed: () => ({ exited: Promise.resolve({ code: null, signal: "SIGSEGV" }) }),
  // Closes none of its streams, as a Worker that is cut off
  open() {
    const stdout = new TransformStream();
    const exited = Promise.withResolvers();
    stdout.writable.getWriter().write(new TextEncoder().encode("said before\n"));
    return {
      stdin: new WritableStream({ write: () => new Promise(() => {}) }),
      stdout: stdout.readable,
      exited: exited.promise,
      kill: (signal) => exited.resolve({ signal }),
    };
  },
  // The errors of `spawn`
  refused() {
    throw new DOMException("not in this page", "NotAllowedError");
  },
  unsupported: () => Promise.reject(new DOMException("not with this", "NotSupportedError")),
  missing: () => Promise.reject(new DOMException("no such program", "NotFoundError")),
  broken: () => Promise.reject(new Error("the script did not load")),
  nothing: () => undefined,
  streamless: () => ({ exited: new Promise(() => {}), stdout: "text" }),
  // Refused, with an end that fails: nobody waits for it
  rejected: () => ({ exited: Promise.reject(new Error("load failed")), stdout: "text" }),
};

const PROCESS_SCRIPTS = {
  process_run: { options: () => ({ process: threadProcesses() }) },
  process_signals: { options: () => ({ process: threadProcesses() }) },
  // As a child itself, with a table that fails to forget a process
  process_fake: {
    options() {
      let next = 3;
      const table = { register: () => next++, remove: () => Promise.reject(new Error("no relay")) };
      return { process: { spawn: (request) => FAKES[request.program](request), table, pid: 2 } };
    },
  },
  process_unsupported: {
    options: (ctx) => ({ process: threadProcesses(), ...addNetwork(ctx, { loopback: true }) }),
  },
  // The page says why it starts none
  process_unavailable: {
    options: () => ({ process: { unavailable: "this page starts no processes" } }),
    async started(run, ctx) {
      const table = JSON.stringify(run.processes.list());
      await run;
      processNote(ctx, `the table: ${table}`);
    },
  },
  process_clock: { options: () => ({ process: threadProcesses(), clock: {} }) },

  // `onProcesses` is told the same list, whenever it changes
  process_limit: {
    options(ctx) {
      ctx.begun = Date.now();
      ctx.told = [];
      return { process: { ...threadProcesses(), limit: 2, onProcesses: (list) => ctx.told.push(list) } };
    },
    async started(run, ctx) {
      await untilLine(ctx, "two run");
      // When they started differs from run to run: only whether it is a time of this one
      const inRun = (time) => time >= ctx.begun && time <= Date.now();
      processNote(ctx, JSON.stringify(run.processes.list().map((p) => ({ ...p, started: inRun(p.started) }))));
      processNote(ctx, `SIGTERM to 3: ${run.processes.kill(3)}, to 9: ${run.processes.kill(9)}`);
      await run;
      processNote(ctx, `after the end: ${JSON.stringify(run.processes.list())}`);
      for (const list of ctx.told) {
        processNote(ctx, `told: ${list.map((p) => `${p.pid} ${p.state}`).join(", ") || "none"}`);
      }
    },
  },

  // The parent ends while a child and its child run: both are stopped.
  process_parent_end: {
    options(ctx) {
      ctx.runs = [];
      return { process: threadProcesses(ctx.runs) };
    },
    async started(run, ctx) {
      await run;
      const ends = await Promise.all(ctx.runs);
      processNote(ctx, `${ends.length} runs ended: ${ends.map((e) => e.signal).join(" ")}`);
      processNote(ctx, `left: ${run.processes.list().length}`);
    },
  },

  // The output goes to a stream read only once the program has nothing else to do: what it writes
  // at its end is all there, though the stream was full.
  process_full_output: {
    options(ctx) {
      ctx.pipe = bytePipe();
      return { onStdout: undefined, stdout: ctx.pipe.writable };
    },
    async started(run, ctx) {
      await sleep(200);
      const text = await new Response(ctx.pipe.readable).text();
      const lines = text.split("\n");
      processNote(ctx, `${text.length} characters, ${lines.length} lines, the last ${JSON.stringify(lines.at(-2))}`);
    },
  },

  // The reader went away: the write fails in the program, and the last one at its end too.
  process_closed_output: {
    options(ctx) {
      ctx.pipe = bytePipe();
      return { onStdout: undefined, stdout: ctx.pipe.writable };
    },
    started: (run, ctx) => ctx.pipe.readable.cancel(),
  },

  // Nobody reads: a fatal error rejects the run all the same.
  process_stuck_fatal: {
    options(ctx) {
      ctx.pipe = bytePipe();
      return { onStdout: undefined, stdout: ctx.pipe.writable };
    },
  },

  // Nobody reads: a signal still ends a program whose last output waits.
  process_stuck_output: {
    options(ctx) {
      ctx.pipe = bytePipe();
      return { onStdout: undefined, stdout: ctx.pipe.writable };
    },
    async started(run, ctx) {
      let ended = false;
      run.then(() => (ended = true));
      await sleep(200);
      processNote(ctx, `ended: ${ended}`);
      run.signal("SIGCHLD");
      run.signal("SIGTERM");
      const { exitCode, signal, report } = await run;
      processNote(ctx, JSON.stringify({ exitCode, signal, report }));
    },
  },
};

const processSection = {
  async setup(ctx) {
    return PROCESS_SCRIPTS[caseName(ctx)]?.options(ctx) ?? {};
  },
  started(run, ctx) {
    return PROCESS_SCRIPTS[caseName(ctx)]?.started?.(run, ctx);
  },
  async teardown() {},
};
// ---- end process ----

// ---- listeners (M7-80) ----
// The cases listeners_* (docs/spec/web.md 6.2): a tree of processes (`threadProcesses`) with the
// network inside the page.
const LISTENERS_SCRIPTS = {
  // The servers are in the children: the driver asks them, and ends the program.
  async listeners_fetch(run, ctx) {
    const url = "http://localhost:8080";
    const early = await run.network.fetch(8080, `${url}/`);
    processNote(ctx, `before the servers: ${early.status}`);
    await untilLine(ctx, "ready");
    for (let i = 0; listenersText(ctx.told.at(-1) ?? []) !== "8080 http"; i++) {
      if (i === 500) {
        throw new Error(`the servers of the case did not run: ${JSON.stringify(ctx.told)}`);
      }
      await sleep(10);
    }
    // Until both serve
    const names = new Set();
    for (let i = 0; names.size < 2; i++) {
      if (i === 500) {
        throw new Error(`only ${[...names]} answered`);
      }
      names.add((await (await run.network.fetch(8080, `${url}/`)).text()).split(" ")[0]);
      await sleep(5);
    }
    const answers = [];
    for (const path of ["/a", "/b"]) {
      const response = await run.network.fetch(8080, url + path, { method: "POST", body: "x".repeat(200000) });
      answers.push((await response.text()).replace(/^\w+/, (name) => (names.delete(name) ? "a server" : "the same")));
    }
    answers.forEach((answer) => processNote(ctx, answer));
    // A server stopped while it answers, and while one waits for its answer
    const response = await run.network.fetch(8080, `${url}/stream`);
    const reader = response.body.getReader();
    let text = "";
    while (!text.includes("part 3\n")) {
      text += new TextDecoder().decode((await reader.read()).value);
    }
    processNote(ctx, `${response.status} ${JSON.stringify(text)}`);
    const waiting = run.network.fetch(8080, `${url}/wait`).then(
      () => "answered",
      (e) => e.message,
    );
    // One gives up: its server learns that
    const given = await run.network.fetch(8080, `${url}/stream`);
    await given.body.cancel();
    // The connections of the page go to the children too
    const conn = await run.network.connect(8080);
    await writeText(conn.writable, "GET /raw HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    processNote(ctx, `raw: ${(await readText(conn.readable)).split("\r\n")[0]}`);
    // One whose body the page still sends
    let unsent = "read on";
    const endless = new ReadableStream({
      pull: (controller) => controller.enqueue(new Uint8Array(1000)),
      cancel: () => (unsent = "canceled"),
    });
    const sending = run.network
      .fetch(8080, `${url}/wait`, { method: "POST", body: endless, duplex: "half" })
      .catch((e) => e.message);
    await sleep(20);
    for (const { pid } of run.processes.list().slice(1)) {
      run.processes.kill(pid, "SIGKILL");
    }
    const failure = await sending;
    await sleep(20);
    processNote(ctx, `sending: ${failure}, ${unsent}`);
    const rest = await reader.read().then(
      () => "more",
      (e) => e.message,
    );
    processNote(ctx, `the stream: ${rest}`);
    processNote(ctx, `the wait: ${await waiting}`);
    processNote(ctx, `after the servers: ${(await run.network.fetch(8080, `${url}/`)).status}`);
    run.signal("SIGTERM");
    await run;
    processNote(ctx, `told: ${ctx.told.map((l) => `[${listenersText(l)}]`).join(" ")}`);
  },
};

const listenersSection = {
  async setup(ctx) {
    if (!caseName(ctx).startsWith("listeners_")) {
      return {};
    }
    ctx.told = [];
    const onListeners = (listeners) => ctx.told.push(listeners);
    return { process: threadProcesses(), ...addNetwork(ctx, { loopback: true, onListeners }) };
  },
  started(run, ctx) {
    return LISTENERS_SCRIPTS[caseName(ctx)]?.(run, ctx);
  },
  async teardown() {},
};
// ---- end listeners ----

// ---- pipes (M7-81) ----
// The cases pipes_* (docs/spec/web.md 3.12, 4.12): a tree of processes (`threadProcesses`).
// The fakes of `pipes_fake`, by the name of the program.
const PIPE_FAKES = {
  bare: () => ({ exited: sleep(50).then(() => ({ code: 0 })) }),
  // Says what it is told, and ends with its input
  echo() {
    const both = new TransformStream();
    const exited = Promise.withResolvers();
    const [out, seen] = both.readable.tee();
    seen.pipeTo(new WritableStream()).then(() => exited.resolve({ code: 0 }));
    return { stdin: both.writable, stdout: out, exited: exited.promise };
  },
  // Takes nothing, and runs on for a while
  broken: () => ({
    stdin: new WritableStream({ write: () => Promise.reject(new Error("no more")) }),
    stdout: textStream("said"),
    exited: sleep(200).then(() => ({ code: 0 })),
  }),
  // Its output fails after a piece
  failing() {
    let said = false;
    const stdout = new ReadableStream({
      pull(controller) {
        if (said) {
          controller.error(new Error("lost"));
        } else {
          said = true;
          controller.enqueue(new TextEncoder().encode("half"));
        }
      },
    });
    return { stdout, exited: sleep(50).then(() => ({ code: 0 })) };
  },
  // Streams that cannot be used: the start fails
  locked() {
    const stdin = new WritableStream();
    stdin.getWriter();
    return { stdin, stdout: textStream("x"), exited: new Promise(() => {}) };
  },
  same() {
    const stdout = textStream("x");
    return { stdout, stderr: stdout, exited: new Promise(() => {}) };
  },
  refused() {
    throw new DOMException("not in this page", "NotAllowedError");
  },
};

const pipesSection = {
  async setup(ctx) {
    const name = caseName(ctx);
    if (name === "pipes_fake") {
      return { process: { spawn: (request) => PIPE_FAKES[request.program]() } };
    }
    return name.startsWith("pipes_") ? { process: threadProcesses() } : {};
  },
  async teardown() {},
};
// ---- end pipes ----

// ---- supervisor (M7-82) ----
// The cases supervisor_* and app_worker_* (docs/spec/stdlib/Puy.Process/README.md 6.1,
// docs/spec/stdlib/Puy.Workers/README.md 7): the children are parts of the same program
// (`threadProcesses`).
const supervisorSection = {
  async setup(ctx) {
    return /^(supervisor|app_worker)_/.test(caseName(ctx)) ? { process: threadProcesses() } : {};
  },
  async teardown() {},
};
// ---- end supervisor ----

// ---- canvas (M7-94) ----
// The cases canvas_* (docs/spec/web.md 3.13, 4.14). Node has no canvas: the cases draw on a fake one,
// which writes what it is told as lines `[<name>] …` among the program's. What a real one shows is
// checked in Chromium (browser.mjs).

// The state of a fake context: what a new one has. `font` is as the browsers have it, and `filter`
// is not known, as in Safari.
const newCanvasState = () => ({
  matrix: [1, 0, 0, 1, 0, 0],
  fillStyle: "#000000",
  strokeStyle: "#000000",
  globalAlpha: 1,
  font: "10px sans-serif",
  textAlign: "start",
  textBaseline: "alphabetic",
  globalCompositeOperation: "source-over",
  shadowColor: "rgba(0, 0, 0, 0)",
  shadowOffsetX: 0,
  imageSmoothingEnabled: true,
  lineWidth: 1,
  lineCap: "butt",
  lineJoin: "miter",
  miterLimit: 10,
  lineDashOffset: 0,
});

// The glue marks the context with these when the page may run (`OpenCanvas.leave`): not written,
// because when that is depends on how long the program runs
const CANVAS_MARKS = { miterLimit: 10.001, lineDashOffset: 0.001, shadowOffsetX: 0.001 };
const isCanvasMark = (key, value) => CANVAS_MARKS[key] === value && value !== undefined;

const canvasText = (v) => (ArrayBuffer.isView(v) || Array.isArray(v) ? `[${[...v].join(" ")}]` : (v?.name ?? String(v)));

// A canvas of `width` by `height` pixels. Its `state` is what the context has now, and `log` writes a
// line.
function fakeCanvas(name, width, height, write) {
  const log = (text) => write(`[${name}] ${text}\n`);
  const canvas = { name, state: newCanvasState(), stack: [], log };
  let size = [width, height];
  const special = {
    save() {
      log("save");
      canvas.stack.push({ ...canvas.state });
    },
    restore() {
      log("restore");
      canvas.state = canvas.stack.pop() ?? canvas.state;
    },
    transform(a, b, c, d, e, f) {
      log(`transform ${[a, b, c, d, e, f].join(" ")}`);
      const [A, B, C, D, E, F] = canvas.state.matrix;
      canvas.state.matrix = [
        A * a + C * b,
        B * a + D * b,
        A * c + C * d,
        B * c + D * d,
        A * e + C * f + E,
        B * e + D * f + F,
      ];
    },
    getTransform() {
      const [a, b, c, d, e, f] = canvas.state.matrix;
      return { a, b, c, d, e, f };
    },
    // The text "fail" stands for what a browser fails on
    fillText(text, x, y) {
      if (text === "fail") {
        throw new Error("the fake fails");
      }
      log(`fillText ${JSON.stringify(text)} ${x} ${y}`);
    },
    measureText: (text) => ({ width: text.length, fontBoundingBoxAscent: 8, fontBoundingBoxDescent: 2 }),
    getImageData(x, y, w, h, options) {
      log(`getImageData ${x} ${y} ${w} ${h} ${options.colorSpace}`);
      return { data: Uint8ClampedArray.from({ length: w * h * 4 }, (_, i) => i) };
    },
  };
  const gradient = (kind) => (...at) => ({
    name: `${kind}(${at.join(" ")})`,
    addColorStop(offset, color) {
      this.name += ` ${offset} ${color}`;
    },
  });
  special.createLinearGradient = gradient("linear");
  special.createRadialGradient = gradient("radial");
  const context = new Proxy(special, {
    has: (_, key) => key in canvas.state,
    get: (_, key) =>
      special[key] ??
      canvas.state[key] ??
      ((...args) => log([key, ...args.map(canvasText)].join(" "))),
    set(_, key, value) {
      const last = isCanvasMark(key, canvas.state[key]) ? newCanvasState()[key] : canvas.state[key];
      if (last !== value && !isCanvasMark(key, value)) {
        log(`${key} = ${canvasText(value)}`);
      }
      canvas.state[key] = value;
      return true;
    },
  });
  // A new size takes all of the state
  const resize = (at) => ({
    get: () => size[at],
    set(n) {
      size[at] = n;
      canvas.state = newCanvasState();
      canvas.stack = [];
    },
  });
  Object.defineProperties(canvas, { width: resize(0), height: resize(1) });
  canvas.getContext = () => context;
  return canvas;
}

// What an image of the program is in: takes the pixels, and nothing larger than 100 pixels.
class FakeOffscreenCanvas {
  constructor(width, height) {
    this.name = `image ${width}x${height}`;
  }
  getContext() {
    const canvas = this;
    return {
      putImageData({ data, width }) {
        if (width > 100) {
          throw new Error("too large");
        }
        canvas.name += ` ${canvasText(data)}`;
      },
    };
  }
}

class FakeImageData {
  constructor(data, width, height) {
    Object.assign(this, { data: data.slice(), width, height });
  }
}

const CANVAS_CASES = {
  // The commands one by one, and what the page finds after them
  canvas_commands: {
    canvases(write) {
      globalThis.OffscreenCanvas = FakeOffscreenCanvas;
      globalThis.ImageData = FakeImageData;
      const page = fakeCanvas("page", 4, 2, write);
      // What the page left on it
      Object.assign(page.state, { matrix: [2, 0, 0, 2, 0, 0], textBaseline: "top", fillStyle: "red" });
      CANVAS_CASES.canvas_commands.page = page;
      return {
        page,
        webgl: { getContext: () => null },
        broken: {
          getContext() {
            throw new Error("it was given to a worker");
          },
        },
      };
    },
    async started(run) {
      const { page } = this;
      await run;
      const { matrix, textBaseline, fillStyle } = page.state;
      page.log(`left: ${matrix.join(" ")}, ${textBaseline}, ${fillStyle}, ${page.stack.length} saved`);
    },
  },

  // Canvases given while the program runs, and what the page does to one that is open
  canvas_wait: {
    canvases: () => undefined,
    async started(run, ctx) {
      const write = (text) => ctx.stdout.push(text);
      const js = (text) => write(`[js] ${text}\n`);
      await untilLine(ctx, "waiting");
      for (const [name, canvas] of [["chart", "chart"], ["chart", null], ["chart", {}], [1, null]]) {
        try {
          run.canvases.set(name, canvas);
          js("given");
        } catch (e) {
          js(`${e.name}: ${e.message}`);
        }
      }
      js(`deleted: ${run.canvases.delete("chart")}`);
      // Another name wakes nobody
      run.canvases.set("other", fakeCanvas("other", 1, 1, write));
      const chart = fakeCanvas("chart", 100, 50, write);
      run.canvases.set("chart", chart);
      await untilLine(ctx, "drawn");
      // The page draws on it while the program has it open: the program sets all it needs again
      chart.getContext("2d").fillStyle = "blue";
      chart.getContext("2d").textBaseline = "top";
      // The settings of lines, two of the marks of the glue: this is not another size
      chart.getContext("2d").miterLimit = 4;
      chart.getContext("2d").lineDashOffset = 2;
      run.canvases.set("drawn on", chart);
      await untilLine(ctx, "drawn again");
      // Another size takes the state of the program too, and the page has another scale
      chart.width = 300;
      chart.height = 150;
      chart.state.matrix = [3, 0, 0, 3, 0, 0];
      chart.state.textBaseline = "top";
      js(`deleted: ${run.canvases.delete("chart")}`);
      run.canvases.set("resized", chart);
      await untilLine(ctx, "drawn on the new size");
      // As after the first change, but the program draws nothing after it
      const last = fakeCanvas("last", 10, 10, write);
      run.canvases.set("last", last);
      await untilLine(ctx, "drawn on the last");
      last.width = 20;
      last.state.matrix = [2, 0, 0, 2, 0, 0];
      last.getContext("2d").save();
      run.canvases.set("end", chart);
      await run;
      for (const { log, state, stack } of [chart, last]) {
        log(`left: ${state.matrix.join(" ")}, ${state.textBaseline}, ${state.globalAlpha}, ${stack.length} saved`);
      }
      run.canvases.set("late", chart);
    },
  },
};

const canvasSection = {
  async setup(ctx) {
    const canvases = CANVAS_CASES[caseName(ctx)]?.canvases((text) => ctx.stdout.push(text));
    return canvases === undefined ? {} : { canvases };
  },
  started(run, ctx) {
    return CANVAS_CASES[caseName(ctx)]?.started(run, ctx);
  },
  async teardown() {},
};
// ---- end canvas ----

const SECTIONS = [core, fetchSection, websocketSection, callSection, sqliteSection, serveSection, socketsSection, clockSection, stdinSection, signalsSection, processSection, listenersSection, pipesSection, supervisorSection, canvasSection];

// The exports the glue calls (crates/puy-runtime-web/src/entry.rs).
const EXPORTS = [
  "memory",
  "puy_alloc",
  "puy_free",
  "puy_version",
  "puy_start",
  "puy_run",
  "puy_complete",
  "puy_describe",
  "puy_interrupt",
  "puy_signal",
  "puy_network",
  "puy_clock_manual",
  "puy_clock_advance_to",
  "puy_clock_set_wall",
  "puy_clock_next_timer",
  "puy_stdin_pipe",
  "puy_stdin_write",
  "puy_stdin_close",
  "puy_process",
  "puy_process_unavailable",
];

function parseArgs(argv) {
  const positional = [];
  const ctx = { args: [] };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--arg") {
      ctx.args.push(argv[++i]);
    } else if (a === "--stdin") {
      ctx.stdin = argv[++i];
    } else if (a === "--memory-limit") {
      ctx.memoryLimit = Number(argv[++i]);
    } else if (a === "--unpacker") {
      ctx.unpacker = argv[++i];
    } else if (a === "--unpack-limit") {
      ctx.unpackLimit = Number(argv[++i]);
    } else if (a === "--self-test") {
      ctx.selfTest = true;
    } else {
      positional.push(a);
    }
  }
  [ctx.glue, ctx.wasm, ctx.payload] = positional;
  return ctx;
}

async function runCase(glue, ctx) {
  const stdout = [];
  const stderr = [];
  const options = {
    wasm: await readFile(ctx.wasm),
    payload: await readFile(ctx.payload),
    onStdout: (t) => stdout.push(t),
    onStderr: (t) => stderr.push(t),
  };
  // A driver may write lines of its own among the program's (the section clock)
  ctx.stdout = stdout;
  for (const section of SECTIONS) {
    Object.assign(options, await section.setup(ctx));
  }
  let result;
  try {
    const run = glue.start(options);
    const ended = () => {
      ctx.ended = true;
    };
    run.then(ended, ended);
    // What the sections do with the program while it runs (`started(run, ctx)`). A failure is
    // written at once (the program may then wait forever) and fails the case.
    let driverError = null;
    const drivers = SECTIONS.map((section) =>
      Promise.resolve(section.started?.(run, ctx)).catch((e) => {
        driverError ??= e;
        process.stderr.write(`run.mjs: the driver of the case failed: ${e?.stack ?? e}\n`);
      }),
    );
    const r = await run;
    await Promise.all(drivers);
    if (driverError !== null) {
      throw driverError;
    }
    result = { exitCode: r.exitCode, report: r.report, fatal: null };
  } catch (e) {
    if (!(e instanceof glue.PuyFatalError)) {
      throw e;
    }
    result = { exitCode: e.exitCode, report: "", fatal: e.message };
  } finally {
    for (const section of SECTIONS) {
      await section.teardown();
    }
  }
  return { ...result, stdout, stderr };
}

async function selfTest(glue, ctx) {
  const module = await WebAssembly.compile(await readFile(ctx.wasm));
  const wasmImports = WebAssembly.Module.imports(module)
    .filter((i) => i.module === "puy")
    .map((i) => i.name)
    .sort();
  const otherImports = WebAssembly.Module.imports(module)
    .filter((i) => i.module !== "puy")
    .map((i) => `${i.module}.${i.name}`);
  const exports = WebAssembly.Module.exports(module).map((e) => e.name);
  const missingExports = EXPORTS.filter((e) => !exports.includes(e));
  // The default sinks: one call of the console per line
  const calls = [];
  const { log, error } = console;
  console.log = (t) => calls.push(["log", t]);
  console.error = (t) => calls.push(["error", t]);
  let exitCode;
  try {
    exitCode = (await glue.start({ wasm: module, payload: await readFile(ctx.payload) })).exitCode;
  } finally {
    console.log = log;
    console.error = error;
  }
  // `files` needs a runtime with a file system (the Playground's `puy_files`; docs/spec/web.md
  // 6.1): this one has none
  let filesRefused = null;
  try {
    await glue.start({ wasm: module, payload: await readFile(ctx.payload), files: { "a.txt": "a" } });
  } catch (e) {
    filesRefused = String(e?.message ?? e);
  }
  // A `network` that is not one refuses the start (docs/spec/web.md 4.10)
  const networkRefused = [];
  for (const network of [1, { fetch: "fetch" }, { loopback: true, onListeners: {} }]) {
    try {
      await glue.start({ wasm: module, payload: await readFile(ctx.payload), network });
      networkRefused.push("started");
    } catch (e) {
      networkRefused.push(`${e?.name}: ${e?.message ?? e}`);
    }
  }
  // A `clock` that is not one refuses the start, and `run.clock` gives the same error; an
  // option that is not one with a good `clock` leaves no move waiting (docs/spec/web.md 4.11)
  const clockRefused = [];
  for (const options of [{ clock: 1 }, { clock: { wall: "x" } }, { clock: {}, memoryLimit: -1 }]) {
    const run = glue.start({ wasm: module, payload: await readFile(ctx.payload), ...options });
    const outcome = (p) =>
      p.then(
        () => "resolved",
        (e) => `${e?.name}: ${e?.message ?? e}`,
      );
    const read = () => {
      try {
        run.clock.now();
        return "read";
      } catch (e) {
        return `${e?.name}: ${e?.message ?? e}`;
      }
    };
    const advance = outcome(run.clock.advance(1));
    clockRefused.push(`${await outcome(run)} / advance: ${await advance} / now: ${read()}`);
  }
  // A `stdin` that is not a string, bytes or a pipe refuses the start, and `run.stdin.write`
  // gives the same error; with an option that is not one, a write waits for nothing
  // (docs/spec/web.md 4.2)
  const stdinRefused = [];
  for (const options of [
    { stdin: { pipe: false } },
    { stdin: { pipe: true, size: 1 } },
    { stdin: { pipe: true, limit: 0 } },
    { stdin: { pipe: true, limit: 1.5 } },
    { stdin: { pipe: true }, memoryLimit: -1 },
  ]) {
    const run = glue.start({ wasm: module, payload: await readFile(ctx.payload), ...options });
    const outcome = (p) =>
      p.then(
        () => "resolved",
        (e) => `${e?.name}: ${e?.message ?? e}`,
      );
    const write = outcome(run.stdin.write("x"));
    stdinRefused.push(`${await outcome(run)} / write: ${await write}`);
  }
  // `run.signal` refuses at once a name that is not one of a signal it sends (docs/spec/web.md 4.8)
  const signalsRefused = [];
  {
    const run = glue.start({ wasm: module, payload: await readFile(ctx.payload), onStdout() {} });
    for (const name of ["SIGSTOP", "sigTerm", 15, "toString", undefined]) {
      try {
        run.signal(name);
        signalsRefused.push("sent");
      } catch (e) {
        signalsRefused.push(`${e?.name}: ${e?.message ?? e}`);
      }
    }
    await run;
  }
  // Options of the processes that are not ones refuse the start (docs/spec/web.md 4.1, 4.12)
  const processRefused = [];
  const spawn = () => {};
  for (const options of [
    { process: 1 },
    { process: {} },
    { process: { spawn, limit: 0 } },
    { process: { spawn, table: {} } },
    { process: { spawn, listeners: [{}] } },
    { process: { spawn, onProcesses: {} } },
    { process: { unavailable: "" } },
    { process: { spawn, unavailable: "both" } },
    { stdout: 1 },
    { stdout: new WritableStream(), onStdout() {} },
    { stdoutBuffering: "none" },
  ]) {
    try {
      await glue.start({ wasm: module, payload: await readFile(ctx.payload), ...options });
      processRefused.push("started");
    } catch (e) {
      processRefused.push(`${e?.name}: ${e?.message ?? e}`);
    }
  }
  // `workerProcesses` (4.13): options that are not ones, and here, where there are no Web Workers
  for (const options of [false, { programs: "app.puyc" }, undefined]) {
    try {
      processRefused.push(JSON.stringify(glue.workerProcesses(options)));
    } catch (e) {
      processRefused.push(`${e?.name}: ${e?.message ?? e}`);
    }
  }
  // What is not a canvas refuses the start (docs/spec/web.md 4.14)
  const canvasesRefused = [];
  for (const canvases of [1, { chart: "chart" }, { chart: null }]) {
    try {
      await glue.start({ wasm: module, payload: await readFile(ctx.payload), canvases });
      canvasesRefused.push("started");
    } catch (e) {
      canvasesRefused.push(`${e?.name}: ${e?.message ?? e}`);
    }
  }
  // A worker without a name (a Service Worker) can import the glue
  globalThis.self = globalThis;
  globalThis.WorkerGlobalScope = Object;
  try {
    const { VERSION } = await import(`${pathToFileURL(ctx.glue).href}?unnamed`);
    processRefused.push(`imported ${VERSION === glue.VERSION}`);
  } catch (e) {
    processRefused.push(`${e?.name}: ${e?.message ?? e}`);
  }
  return {
    canvasesRefused,
    clockRefused,
    processRefused,
    stdinRefused,
    signalsRefused,
    glueImports: glue.importNames(),
    filesRefused,
    networkRefused,
    wasmImports,
    otherImports,
    missingExports,
    console: calls,
    exitCode,
  };
}

const ctx = parseArgs(process.argv.slice(2));
const glue = await import(pathToFileURL(ctx.glue).href);
const out = ctx.selfTest ? await selfTest(glue, ctx) : await runCase(glue, ctx);
process.stdout.write(`${JSON.stringify(out)}\n`);
