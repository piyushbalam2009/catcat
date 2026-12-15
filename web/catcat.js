const form = document.querySelector("#search-form");
const input = document.querySelector("#query");
const status = document.querySelector("#status");
const results = document.querySelector("#hits");
let pending;

function resultItem(hit) {
  let url;
  try {
    url = new URL(hit.url);
  } catch {
    return null;
  }
  if (!["https:", "http:"].includes(url.protocol)) return null;

  const item = document.createElement("li");
  const site = document.createElement("div");
  site.className = "site";
  site.textContent = url.hostname;
  const heading = document.createElement("h2");
  const link = document.createElement("a");
  link.href = url.href;
  link.textContent = hit.title || url.hostname;
  heading.append(link);
  const snippet = document.createElement("p");
  snippet.className = "snippet";
  snippet.textContent = hit.snippet || "";
  item.append(site, heading, snippet);
  return item;
}

async function showQuery() {
  pending?.abort();
  const query = (new URLSearchParams(location.search).get("q") || "").trim();
  input.value = query;
  document.body.classList.toggle("has-query", Boolean(query));
  results.replaceChildren();
  status.textContent = "";
  if (!query) return;

  if (new TextEncoder().encode(query).length > 512) {
    status.textContent = "That search is too long. Try a shorter query.";
    return;
  }

  const request = new AbortController();
  pending = request;
  status.textContent = "Searching…";

  try {
    const response = await fetch(`/search?${new URLSearchParams({ q: query })}`, {
      signal: request.signal,
    });
    if (!response.ok) throw new Error("Search failed");
    const hits = await response.json();
    const items = hits.map(resultItem).filter(Boolean);
    if (request.signal.aborted) return;
    results.replaceChildren(...items);
    status.textContent = items.length
      ? `${items.length} ${items.length === 1 ? "result" : "results"} for “${query}”`
      : `No results for “${query}”.`;
  } catch {
    if (!request.signal.aborted) status.textContent = "Search is unavailable. Try again.";
  }
}

form.addEventListener("submit", (event) => {
  event.preventDefault();
  const query = input.value.trim();
  if (!query) {
    input.focus();
    return;
  }
  const destination = `/?${new URLSearchParams({ q: query })}`;
  if (location.pathname + location.search !== destination) history.pushState(null, "", destination);
  showQuery();
});
window.addEventListener("popstate", showQuery);
showQuery();
