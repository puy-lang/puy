// The Service Worker of the Playground's previews (docs/spec/playground.md 6.10, 6.11,
// docs/design/wasm.md 5.12.3). Its scope is the folder's `preview/`, and it caches nothing: the
// Playground and its module are fetched as before.
//
// A URL `preview/<session>/<port>/<path>` is a request to the server of the program that listens on
// `<port>` in the Playground's tab whose session is `<session>` (a random UUID of each tab), and
// `preview/<session>/app/<path>` one for a file of the folder of `web` that the tab built for the
// Web app preview (6.11). The
// worker keeps no state, as it may be stopped between two requests: for each request it asks the
// Playground's tabs of the folder which one owns the session, over a MessageChannel per tab, and
// the owner answers the request over its channel.
//
// The messages over the channel of a tab:
//   to the tab   { type: "request", port, url, method, headers, body }  once the tab said it owns
//                                       the session: `port` is null for the Web app (`app`), and
//                                       `url` http://localhost:<port>/<path> (http://localhost/
//                                       <path> for the Web app),
//                                       `headers` a list of [name, value], `body` an ArrayBuffer
//                                       or null
//                { type: "pull" }       the browser wants more of the body of the response
//                { type: "cancel" }     the browser does not want the rest of it
//   from the tab { type: "owner", owner }  the answer to the question (true: the tab's session)
//                { type: "unserved" }   no server of a running program takes the request (503)
//                { type: "failed", message }  the server failed to answer (502)
//                { type: "head", status, statusText, headers }  the head of the response
//                { type: "chunk", bytes }  a piece of its body (an answer to "pull")
//                { type: "end" }        the body ended
//                { type: "error", message }  the body was cut short

"use strict";

// How long a tab may take to say whether it owns a session (a tab of the folder that is not a
// Playground's says nothing)
const OWNER_WAIT_MS = 3000;
// The statuses of a response without a body (the null body statuses of the Fetch standard)
const NULL_BODY = new Set([101, 103, 204, 205, 304]);
// The methods whose requests have no body
const NO_BODY = new Set(["GET", "HEAD"]);

self.addEventListener("install", () => {
  // A new version takes the place of the old one at once (the previews are opened again)
  self.skipWaiting();
});

self.addEventListener("activate", (event) => {
  event.waitUntil(self.clients.claim());
});

self.addEventListener("fetch", (event) => {
  const scope = new URL(self.registration.scope);
  const url = new URL(event.request.url);
  if (url.origin !== scope.origin || !url.pathname.startsWith(scope.pathname)) {
    return;
  }
  const [session = "", target = "", ...rest] = url.pathname.slice(scope.pathname.length).split("/");
  event.respondWith(answer(event.request, scope, url, session, target, rest));
});

// The response to `request`, a request to the preview `session` of `target` (a port, or `app`).
async function answer(request, scope, url, session, target, rest) {
  const app = target === "app";
  const port = /^[1-9][0-9]{0,4}$/.test(target) ? Number(target) : 0;
  if (!app && (port < 1 || port > 65535)) {
    return gone();
  }
  if (rest.length === 0) {
    // `preview/<session>/<port>` (or `app`): the relative URLs of its page must be under its folder
    return new Response(null, { status: 301, headers: { Location: `${url.pathname}/${url.search}` } });
  }
  const channel = await owner(session);
  if (channel === null) {
    return gone();
  }
  const body = NO_BODY.has(request.method) ? null : await request.arrayBuffer();
  channel.postMessage(
    {
      type: "request",
      port: app ? null : port,
      url: `http://localhost${app ? "" : `:${port}`}/${rest.join("/")}${url.search}`,
      method: request.method,
      headers: [...request.headers],
      body,
    },
    body === null ? [] : [body],
  );
  // The folder of the port: a Location from the root goes under it
  const base = `${scope.pathname}${session}/${target}`;
  return new Promise((resolve) => {
    // The body of the response: a piece is asked for at each pull, so that the server writes no
    // faster than the browser reads
    let controller = null;
    let pulled = null;
    const settle = () => {
      pulled?.();
      pulled = null;
    };
    channel.onmessage = ({ data }) => {
      switch (data.type) {
        case "unserved":
          channel.close();
          resolve(unserved(port));
          break;
        case "failed":
          channel.close();
          resolve(page(502, `${data.message}\n`));
          break;
        case "head": {
          const headers = new Headers(data.headers);
          const location = headers.get("Location");
          if (location !== null && location.startsWith("/") && !location.startsWith("//")) {
            headers.set("Location", base + location);
          }
          let stream = null;
          if (!NULL_BODY.has(data.status) && request.method !== "HEAD") {
            stream = new ReadableStream({
              start(c) {
                controller = c;
              },
              pull() {
                return new Promise((done) => {
                  pulled = done;
                  channel.postMessage({ type: "pull" });
                });
              },
              cancel() {
                channel.postMessage({ type: "cancel" });
                channel.close();
              },
            });
          }
          resolve(new Response(stream, { status: data.status, statusText: data.statusText, headers }));
          if (stream === null) {
            channel.postMessage({ type: "cancel" });
            channel.close();
          }
          break;
        }
        case "chunk":
          controller?.enqueue(new Uint8Array(data.bytes));
          settle();
          break;
        case "end":
          controller?.close();
          settle();
          channel.close();
          break;
        case "error":
          controller?.error(new Error(data.message));
          settle();
          channel.close();
          break;
      }
    };
  });
}

// The channel of the Playground's tab that owns `session`, or null when none does: the tabs of the
// folder, out of the scope, are asked at once; the first that says it owns the session is the
// owner, and those that do not answer in OWNER_WAIT_MS do not own it.
async function owner(session) {
  const scope = self.registration.scope;
  const folder = new URL("./", self.location.href).href;
  const tabs = (await self.clients.matchAll({ includeUncontrolled: true, type: "window" })).filter(
    (client) => client.url.startsWith(folder) && !client.url.startsWith(scope),
  );
  return new Promise((resolve) => {
    let left = tabs.length;
    let found = null;
    const answered = (channel, owns) => {
      if (owns && found === null) {
        found = channel;
        resolve(channel);
      } else {
        channel.close();
      }
      left--;
      if (left === 0 && found === null) {
        resolve(null);
      }
    };
    if (left === 0) {
      resolve(null);
    }
    for (const tab of tabs) {
      const { port1, port2 } = new MessageChannel();
      const timer = setTimeout(() => answered(port1, false), OWNER_WAIT_MS);
      port1.onmessage = ({ data }) => {
        clearTimeout(timer);
        port1.onmessage = null;
        answered(port1, data?.type === "owner" && data.owner === true);
      };
      tab.postMessage({ type: "puy-preview", session }, [port2]);
    }
  });
}

// A short page of text
function page(status, text) {
  return new Response(text, { status, headers: { "Content-Type": "text/plain; charset=utf-8" } });
}

// The preview's tab is gone (closed, or reloaded with another session)
function gone() {
  return page(404, "This preview is gone: open it again from the Playground.\n");
}

// No server of a running program takes the request: the same page as `run.network.fetch` gives
// (docs/spec/web.md 4.9)
function unserved(port) {
  return page(503, `No server listens on port ${port}: run the program first.\n`);
}
