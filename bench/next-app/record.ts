// Runs after `next build`: asks Next's own server for everything it serves and keeps the replies in .next/quench.json for the hosts: headers, the file each body is, and / and /cart around their holes.
// A body that is not its file, or a hole that is not where it should be, fails the build.
import { spawn } from "node:child_process";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { added, CART } from "./lib/cart.ts";
import { html, inScript, model, utf8Length } from "./lib/element.ts";
import { filled } from "./lib/host.ts";
import { type HolePath, HOLES } from "./lib/holes.ts";
import type { ApiPath } from "./lib/handlers.ts";
import { fileKey, type HoleKind } from "./lib/record.ts";

const PORT = 3458;
const read = (path: string): string => readFileSync(new URL(path, import.meta.url), "utf8");
const under = (dir: string): string[] => {
  const root = fileURLToPath(new URL(dir, import.meta.url));
  return readdirSync(root, { recursive: true, withFileTypes: true }).filter((e) => e.isFile()).map((e) => relative(root, join(e.parentPath, e.name)));
};

const REQUEST_ID = String.raw`\\"\$\\",\\"\$L\w+\\",\\"([\w-]{21})v\\"`;
const requestIdOf = (body: string): string | undefined => new RegExp(REQUEST_ID).exec(body)?.[1];
// Visitors the record is tried on: other lengths, marks that HTML, JSON and scripts escape, ids that do not exist.
const VISITORS = [
  { "accept-language": "de-CH,de;q=0.9", cookie: "" },
  { "accept-language": `a<b>&"c'\\d$`, cookie: "a=b; cart=1" },
  { "accept-language": ",en", cookie: "cart=0" },
  { "accept-language": "$x", cookie: "cart=1.2.3.4.999.x.7" },
  { "accept-language": "x".repeat(300), cookie: "cart=" + Array.from({ length: 60 }, (_, i) => i + 1).join(".") },
];

// Each set of headers once; a reply has the number of its set. Headers of the connection are the host's own business.
const CONNECTION = ["date", "connection", "keep-alive", "transfer-encoding", "content-length", "etag", "set-cookie"];
const sets: string[] = [];
function headers(reply: Response, but: readonly string[] = []): number {
  const set = JSON.stringify(Object.fromEntries([...reply.headers].filter(([name]) => !CONNECTION.includes(name) && !but.includes(name))));
  if (!sets.includes(set)) sets.push(set);
  return sets.indexOf(set);
}

type Kept = readonly [headers: number, etag: string | null, disk: string];
async function file(reply: Response, disk: string): Promise<Kept> {
  const etag = reply.headers.get("etag");
  if (!Buffer.from(await reply.arrayBuffer()).equals(readFileSync(new URL(disk, import.meta.url)))) throw new Error(`${reply.url}: the reply is not ${disk}`);
  return [headers(reply), etag, disk];
}

const isHole = (path: string): path is HolePath => path in HOLES;

function record(path: string, reply: Response, body: string) {
  if (!isHole(path)) throw new Error(`${path} completes per request, and lib/holes.ts does not know how`);
  const tree = HOLES[path]({ language: "en", cart: undefined });
  const row = model(tree);
  const id = requestIdOf(body);
  const total = [...body.matchAll(/\\n\w+:\[(\d+)\]\\n/g)].at(-1);
  const size = [...body.matchAll(/:o([0-9a-f]+),\w+:/g)].find((m) => body.startsWith(inScript(row), m.index + m[0].length));
  if (id === undefined || total?.[1] === undefined || size?.[1] === undefined) throw new Error(`${path}: the reply has no request id, size or total`);
  const spots: { at: number; length: number; kind: HoleKind }[] = [];
  const all = (text: string, kind: HoleKind, times: number): void => {
    let n = 0;
    for (let at = body.indexOf(text); at >= 0; at = body.indexOf(text, at + 1), n++) spots.push({ at, length: text.length, kind });
    if (n !== times) throw new Error(`${path}: ${n} places for ${kind}, not ${times}`);
  };
  all(html(tree), "html", 1);
  all(inScript(row), "model", 2);
  all(id, "id", 2);
  spots.push({ at: size.index + 2, length: size[1].length, kind: "size" });
  spots.push({ at: total.index + total[0].indexOf("[") + 1, length: total[1].length, kind: "total" });
  spots.sort((a, b) => a.at - b.at);
  const fixed: string[] = [];
  let from = 0;
  for (const spot of spots) {
    fixed.push(body.slice(from, spot.at));
    from = spot.at + spot.length;
  }
  fixed.push(body.slice(from));
  const bytes = utf8Length(row);
  return { headers: headers(reply), fixed, holes: spots.map((s) => s.kind), rowBytes: parseInt(size[1], 16) - bytes, allBytes: Number(total[1]) - bytes };
}

const manifest = JSON.parse(read(".next/prerender-manifest.json")).routes as Record<string, { compute: string }>;
const actions = JSON.parse(read(".next/server/server-reference-manifest.json")).node as Record<string, { exportedName: string }>;
const server = spawn(process.execPath, [".next/standalone/server.js"], { cwd: new URL(".", import.meta.url), env: { ...process.env, PORT: String(PORT), HOSTNAME: "127.0.0.1" }, stdio: "ignore" });
try {
  const ask = (path: string, more: Record<string, string> = {}, body?: string): Promise<Response> =>
    fetch(`http://127.0.0.1:${PORT}${path}`, { headers: { "accept-encoding": "identity", "accept-language": "en", ...more }, ...(body === undefined ? {} : { method: "POST", body }) });
  for (let tries = 0; ; tries++) {
    try {
      await ask("/hero.svg");
      break;
    } catch (error) {
      if (tries > 200) throw error;
      await new Promise((done) => setTimeout(done, 50));
    }
  }
  const app = ".next/server/app";
  const dynamic: Record<string, ReturnType<typeof record>> = {};
  const files: Record<string, Kept> = {};
  for (const [path, route] of Object.entries(manifest)) {
    if (path.startsWith("/_")) continue;
    if (route.compute === "resuming") {
      const reply = await ask(path);
      const page = record(path, reply, await reply.text());
      dynamic[path] = page;
      for (const visitor of VISITORS) {
        const said = await (await ask(path, visitor)).text();
        const header = (name: string): string | undefined => new Map(Object.entries(visitor)).get(name) ;
        if (filled(path, page, { header }, requestIdOf(said) ?? "") !== said) throw new Error(`${path}: the filled record is not Next's reply for ${JSON.stringify(visitor)}`);
      }
    } else {
      files[path] = await file(await ask(path), `${app}${path}.html`);
    }
  }
  for (const name of under(`${app}/`)) {
    const [, page, segment] = /^(.*?)(?:\.segments(\/.*)\.segment)?\.rsc$/.exec(name) ?? [];
    if (page === undefined) continue;
    const path = page === "index" ? "/" : `/${page}`;
    if (!(path in manifest) || path.startsWith("/_")) continue;
    const prefetch: Record<string, string> = segment === undefined ? {} : { "next-router-prefetch": "1", "next-router-segment-prefetch": segment };
    files[fileKey(path, true, segment)] = await file(await ask(path, { rsc: "1", ...prefetch }), `${app}/${name}`);
  }
  const assets: readonly (readonly [string, string])[] = [[".next/static/", "/_next/static/"], ["public/", "/"]];
  for (const [dir, at] of assets) {
    for (const name of under(dir)) files[at + name] = await file(await ask(at + name), dir + name);
  }
  const id = Object.keys(actions).find((key) => actions[key]?.exportedName === "addToCart");
  if (id === undefined) throw new Error("the build has no addToCart");
  const act = await ask("/products/1", { accept: "text/x-component", "content-type": "text/plain;charset=UTF-8", "next-action": id }, "[1]");
  const [before, after] = (act.headers.get("set-cookie") ?? "").split(`=${added(undefined, 1).text};`);
  if (before !== CART || after === undefined) throw new Error("addToCart sets no cart");
  const search: ApiPath = "/api/search";
  writeFileSync(new URL(".next/quench.json", import.meta.url), JSON.stringify({
    build: read(".next/BUILD_ID"),
    // Of the page Next draws again after an action, which the hosts leave out.
    action: { id, headers: headers(act, ["x-action-revalidated", "x-nextjs-cache", "x-nextjs-prerender"]), before: `${before}=`, after: `;${after}` },
    api: headers(await ask(`${search}?q=lamp`)),
    missing: await file(await ask("/no-such-page"), `${app}/_not-found.html`),
    dynamic,
    files,
    headers: sets.map((set): unknown => JSON.parse(set)),
    requestId: REQUEST_ID,
  }));
} finally {
  server.kill();
}
