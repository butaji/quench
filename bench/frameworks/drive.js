// The one definition of what is measured: every app builds its routes from HTTP, and the requests and right answers come from it too.
import { IncomingMessage, ServerResponse, createServer } from "http";
const text = (v) => (typeof v === "string" ? v : JSON.stringify(v));
export const HTTP = [
  { what: "ping", method: "get", path: "/", answer: () => "hi" },
  { what: "query", method: "get", path: "/id/:id", params: { id: "42" }, query: { name: "bun" }, header: ["x-powered-by", "benchmark"], answer: (params, query) => params.id + " " + query.name },
  { what: "body", method: "post", path: "/json", body: { hello: "world", items: [1, 2, 3], user: { id: 7, name: "Ann" } }, answer: (params, query, body) => body },
].map((r) => {
  const { params = {}, query, body } = r, sent = body && text(body);
  const url = r.path.replace(/:(\w+)/g, (_, k) => params[k]) + (query ? "?" + Object.entries(query).map((e) => e.join("=")).join("&") : "");
  const headers = { host: "localhost:3000", accept: "*/*", "user-agent": "bench", ...(sent && { "content-type": "application/json", "content-length": String(sent.length) }) };
  const want = text(r.answer(params, query, body));
  return { ...r, request: [r.method.toUpperCase(), url, headers, sent], right: (got) => got === want };
});
const served = (handle) => createServer(handle).listen(__PORT, "127.0.0.1", () => console.log("ready"));
const bytes = (q) => new Promise((done, no) => { const got = []; q.on("data", (c) => got.push(c)); q.on("end", () => done(Buffer.concat(got))); q.on("error", no); });
export const node = (handle) => __PORT ? served(handle) : (method, url, headers, body) => new Promise((done, no) => {
  const q = new IncomingMessage(method, url, headers, body), s = new ServerResponse(q, (r) => done(Buffer.concat(r.out).toString()));
  s.on("error", no); handle(q, s);
});
export const web = (fetch) => __PORT ? served(async (q, s) => {
  const r = await fetch(new Request("http://" + q.headers.host + q.url, { method: q.method, headers: q.headers, body: q.method === "GET" ? undefined : await bytes(q) }));
  s.writeHead(r.status, Object.fromEntries(r.headers)); s.end(await r.text());
}) : async (method, url, headers, body) => (await fetch(new Request("http://" + headers.host + url, { method, headers, body }))).text();
export async function drive(send, scenarios = HTTP) {
  if (__PORT && scenarios === HTTP) return;
  for (const { what, request = [], right } of scenarios) {
    const got = await send(...request);
    if (!right(got)) { console.log("WRONG " + what + ": " + got.slice(0, 200)); process.exit(1); return; }
  }
  console.log("ready");
  if (__MS) for (const { what, request = [] } of scenarios) {
    const t = performance.now(); let n = 0, d = 0;
    do { for (let i = 0; i < 20; i++, n++) await send(...request); d = performance.now() - t; } while (d < __MS);
    console.log(what + " " + (d * 1000 / n).toFixed(2));
  }
  process.exit(0);
}
