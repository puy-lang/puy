// A single page that shows a screen for each path. The links change the address with the
// History API instead of loading a page; the server answers every path without a file with
// index.html (ServeIndexForMissing), so a screen opened directly or reloaded works too.

const notes = [
  "The whole site is inside one executable.",
  "Text files are kept as gzip and sent as they are.",
  "Reload this page: the server sends index.html again.",
];

const view = document.getElementById("view");

function element(tag, text) {
  const e = document.createElement(tag);
  if (text !== undefined) e.textContent = text;
  return e;
}

function home() {
  const button = element("button", "Ask the server");
  const answer = element("p");
  button.addEventListener("click", async () => {
    const response = await fetch("/api/greeting?name=browser");
    answer.textContent = await response.text();
  });
  return [element("h1", "Home"), element("p", "This page is served by a Pascal program."), button, answer];
}

function note(id) {
  const text = notes[id - 1];
  if (text === undefined) return notFound();
  const parts = [element("h1", `Note ${id}`), element("p", text)];
  if (id < notes.length) {
    const next = element("a", "Next note");
    next.href = `/notes/${id + 1}`;
    parts.push(next);
  }
  return parts;
}

function about() {
  return [
    element("h1", "About"),
    element("p", `You are at ${location.pathname}, which is no file on the server.`),
  ];
}

function notFound() {
  return [element("h1", "Not found"), element("p", `Nothing is at ${location.pathname}.`)];
}

function render() {
  const path = location.pathname;
  const match = /^\/notes\/(\d+)$/.exec(path);
  let parts;
  if (path === "/") parts = home();
  else if (path === "/about") parts = about();
  else if (match) parts = note(Number(match[1]));
  else parts = notFound();
  view.replaceChildren(...parts);
  for (const a of document.querySelectorAll("nav a")) {
    const current = a.pathname === path || (a.pathname.startsWith("/notes/") && match);
    if (current) a.setAttribute("aria-current", "page");
    else a.removeAttribute("aria-current");
  }
}

document.addEventListener("click", (event) => {
  const a = event.target.closest("a");
  if (!a || a.origin !== location.origin || event.ctrlKey || event.metaKey) return;
  event.preventDefault();
  history.pushState(null, "", a.href);
  render();
});

window.addEventListener("popstate", render);
render();
