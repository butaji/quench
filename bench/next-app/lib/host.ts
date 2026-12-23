// Serves what `next build` made, on any engine: files as they are, / and /cart as Next's recorded reply with its holes filled, and the route handlers and the server action by the app's own functions.
// It is not Next's server: no revalidation, no pages that were not built ahead, no compression.
import { added, CART } from "./cart.ts";
import { html, inScript, model, type Tree, utf8Length } from "./element.ts";
import { API, type Handler } from "./handlers.ts";
import { HOLES, type Visitor } from "./holes.ts";
import { fileKey, type FileRecord, type Headers, type PageRecord, type SiteRecord } from "./record.ts";

export interface Ask {
  readonly method: string;
  readonly url: string;
  readonly body: string;
  header(name: string): string | undefined;
}

/** What an engine gives the host: a reader of files under the build, and how it holds a reply. */
export interface Engine<Bytes, Reply> {
  bytes(path: string): Bytes;
  reply(status: number, headers: Headers, body: string | Bytes): Reply;
}

const HANDLERS: ReadonlyMap<string, Handler> = new Map(Object.entries(API));
const RENDERERS: ReadonlyMap<string, (visitor: Visitor) => Tree> = new Map(Object.entries(HOLES));

function decoded(value: string): string {
  const spaced = value.replaceAll("+", " ");
  if (!spaced.includes("%")) return spaced;
  try {
    return decodeURIComponent(spaced);
  } catch {
    return spaced;
  }
}

function query(search: string, name: string): string | null {
  for (const pair of search.split("&")) {
    const eq = pair.indexOf("=");
    if (decoded(eq < 0 ? pair : pair.slice(0, eq)) === name) return eq < 0 ? "" : decoded(pair.slice(eq + 1));
  }
  return null;
}

function cookie(header: string | undefined, name: string): string | undefined {
  if (header === undefined) return undefined;
  for (const pair of header.split(";")) {
    const eq = pair.indexOf("=");
    if (eq > 0 && pair.slice(0, eq).trim() === name) return decoded(pair.slice(eq + 1).trim());
  }
  return undefined;
}

const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";

/** The id Next gives each request, which only names the head of its page. */
function requestId(): string {
  let out = "";
  for (let i = 0; i < 21; i++) out += LETTERS.charAt(Math.floor(Math.random() * 64));
  return out;
}

export function filled(path: string, page: Omit<PageRecord, "headers">, ask: Pick<Ask, "header">, id: string): string {
  const hole = RENDERERS.get(path);
  if (hole === undefined) throw new RangeError("no hole is known for " + path);
  const tree = hole({ language: ask.header("accept-language"), cart: cookie(ask.header("cookie"), CART) });
  const row = model(tree);
  const size = utf8Length(row);
  let out = page.fixed[0] ?? "";
  page.holes.forEach((kind, i) => {
    out += kind === "html" ? html(tree) : kind === "model" ? inScript(row) : kind === "id" ? id : kind === "size" ? (page.rowBytes + size).toString(16) : String(page.allBytes + size);
    out += page.fixed[i + 1] ?? "";
  });
  return out;
}

export function host<Bytes, Reply>(site: SiteRecord, engine: Engine<Bytes, Reply>): (ask: Ask) => Reply {
  const made = new Map<FileRecord, Reply>();

  function kept(status: number, file: FileRecord): Reply {
    const known = made.get(file);
    if (known !== undefined) return known;
    const reply = engine.reply(status, file.headers, engine.bytes(file.disk));
    made.set(file, reply);
    return reply;
  }

  // Next's reply also has the page the visitor is on, drawn again; this one has only what the action returns.
  function action(ask: Ask): Reply {
    const { id, headers, before, after } = site.action;
    if (ask.header("next-action") !== id) return engine.reply(501, {}, "Not Implemented");
    const match = /^\[(\d{1,9})\]$/.exec(ask.body);
    if (match === null) return engine.reply(400, {}, "Bad Request");
    const cart = added(cookie(ask.header("cookie"), CART), Number(match[1]));
    return engine.reply(200, { ...headers, "Set-Cookie": before + cart.text + after }, '0:{"a":"$@1","q":"","i":false,"b":' + JSON.stringify(site.build) + "}\n1:" + String(cart.count) + "\n");
  }

  return (ask) => {
    const mark = ask.url.indexOf("?");
    const path = mark < 0 ? ask.url : ask.url.slice(0, mark);
    if (ask.method === "POST") return action(ask);
    if (ask.method !== "GET" && ask.method !== "HEAD") return engine.reply(405, { Allow: "GET, HEAD, POST" }, "Method Not Allowed");
    const handler = HANDLERS.get(path);
    if (handler !== undefined) {
      const search = mark < 0 ? "" : ask.url.slice(mark + 1);
      const { status, body } = handler((name) => query(search, name));
      return engine.reply(status, site.api, body);
    }
    const rsc = ask.header("rsc") !== undefined;
    const page = rsc ? undefined : site.dynamic.get(path);
    if (page !== undefined) return engine.reply(200, page.headers, filled(path, page, ask, requestId()));
    const file = site.files.get(fileKey(path, rsc, ask.header("next-router-segment-prefetch")));
    if (file === undefined) return kept(404, site.missing);
    return file.etag !== undefined && ask.header("if-none-match") === file.etag ? engine.reply(304, { ETag: file.etag }, "") : kept(200, file);
  };
}
