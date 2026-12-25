// edge function: matches requests against a route tree | data/requests.txt
"use sound";
import { readFileSync } from "node:fs";

type Params = Record<string, string>;
type Handler = (p: Params, q: Params) => { status: number; body: unknown };
class Node { readonly fixed = new Map<string, Node>(); param?: { name: string; node: Node }; rest?: { name: string; on: Map<string, Handler> }; readonly on = new Map<string, Handler>(); }

class Router {
  private readonly root = new Node();
  add(method: string, path: string, h: Handler): this {
    let n = this.root;
    for (const seg of path.split("/").filter(Boolean)) {
      if (seg.startsWith("*")) { n.rest ??= { name: seg.slice(1), on: new Map() }; n.rest.on.set(method, h); return this; }
      if (seg.startsWith(":")) n = (n.param ??= { name: seg.slice(1), node: new Node() }).node;
      else { let next = n.fixed.get(seg); if (!next) n.fixed.set(seg, (next = new Node())); n = next; }
    }
    n.on.set(method, h); return this;
  }
  find(n: Node, segs: string[], i: number, p: Params): [Map<string, Handler>, Params] | null {
    if (i === segs.length) return n.on.size ? [n.on, p] : null;
    const f = n.fixed.get(segs[i]!), hit = f && this.find(f, segs, i + 1, p);
    if (hit) return hit;
    const { param, rest } = n;
    const via = param && this.find(param.node, segs, i + 1, { ...p, [param.name]: decodeURIComponent(segs[i]!) });
    return via || (rest ? [rest.on, { ...p, [rest.name]: segs.slice(i).join("/") }] : null);
  }
  handle(method: string, url: string): { status: number; body: unknown } {
    const [path, search = ""] = url.split("?");
    const hit = this.find(this.root, path!.split("/").filter(Boolean), 0, {});
    if (!hit) return { status: 404, body: "not found" };
    const h = hit[0].get(method);
    if (!h) return { status: 405, body: [...hit[0].keys()] };
    return h(hit[1], Object.fromEntries(search.split("&").filter(Boolean).map(kv => kv.split("=").map(decodeURIComponent) as [string, string])));
  }
}
const app = new Router()
  .add("GET", "/", () => ({ status: 200, body: "home" }))
  .add("GET", "/users/:id", p => ({ status: 200, body: { user: p.id } }))
  .add("DELETE", "/users/:id", p => ({ status: 204, body: null }))
  .add("GET", "/users/me", () => ({ status: 200, body: { user: "self" } }))
  .add("GET", "/orgs/:org/repos/:repo", (p, q) => ({ status: 200, body: { ...p, page: Number(q.page ?? 1) } }))
  .add("GET", "/static/*path", p => ({ status: 200, body: p.path }))
  .add("GET", "/search", (_, q) => (q.q ? { status: 200, body: { q: q.q } } : { status: 400, body: "q is required" }));
function main(file: string): void {
  for (const line of readFileSync(file, "utf8").trim().split("\n")) { const [method, url] = line.split(" "), r = app.handle(method!, url!); console.log(`${r.status} ${line} ${JSON.stringify(r.body)}`); }
}
if (process.argv[2] === "--help") console.log("usage: router FILE"); else main(process.argv[2]!);
