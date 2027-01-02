// Serves what `next build` made, on any engine: files as they are, / and /cart as Next's recorded reply with its holes filled, and the route handlers and the server action by the app's own functions.
// It is not Next's server: no revalidation, no pages that were not built ahead, no compression.
import { added, CART } from "./cart.ts";
import { html, inScript, model, utf8Length } from "./element.ts";
import { API } from "./handlers.ts";
import { HOLES } from "./holes.ts";
import { fileKey, type FileRecord, type Headers, type PageRecord, type SiteRecord } from "./record.ts";

/** The headers of a request by lower-case name, as node:http gives them. */
export type Asked = Readonly<Record<string, string | readonly string[] | undefined>>;

export interface Ask {
  readonly method: string;
  readonly url: string;
  readonly body: string;
  readonly headers: Asked;
}

export interface Reply {
  readonly status: number;
  readonly headers: Headers;
  readonly body: string | Uint8Array;
}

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

function cookie(headers: Asked, name: string): string | undefined {
  const header = headers["cookie"]?.toString();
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

export function filled(path: string, page: Omit<PageRecord, "headers">, headers: Asked, id: string): string {
  const hole = HOLES.get(path);
  if (hole === undefined) throw new RangeError("no hole is known for " + path);
  const tree = hole({ language: headers["accept-language"]?.toString(), cart: cookie(headers, CART) });
  const row = model(tree);
  const size = utf8Length(row);
  let out = page.fixed[0] ?? "";
  page.holes.forEach((kind, i) => {
    out += kind === "html" ? html(tree) : kind === "model" ? inScript(row) : kind === "id" ? id : kind === "size" ? (page.rowBytes + size).toString(16) : String(page.allBytes + size);
    out += page.fixed[i + 1] ?? "";
  });
  return out;
}

/** Answers from SITE; READ gives the bytes of a file under the build. */
export function host(site: SiteRecord, read: (path: string) => Uint8Array): (ask: Ask) => Reply {
  const made = new Map<FileRecord, Reply>();

  function kept(status: number, file: FileRecord): Reply {
    const known = made.get(file);
    if (known !== undefined) return known;
    const reply = { status, headers: file.headers, body: read(file.disk) };
    made.set(file, reply);
    return reply;
  }

  // Next's reply also has the page the visitor is on, drawn again; this one has only what the action returns.
  function action(ask: Ask): Reply {
    const { id, headers, before, after } = site.action;
    if (ask.headers["next-action"] !== id) return { status: 501, headers: [], body: "Not Implemented" };
    const match = /^\[(\d{1,9})\]$/.exec(ask.body);
    if (match === null) return { status: 400, headers: [], body: "Bad Request" };
    const cart = added(cookie(ask.headers, CART), Number(match[1]));
    const body = '0:{"a":"$@1","q":"","i":false,"b":' + JSON.stringify(site.build) + "}\n1:" + String(cart.count) + "\n";
    return { status: 200, headers: [...headers, ["Set-Cookie", before + cart.text + after]], body };
  }

  return (ask): Reply => {
    const mark = ask.url.indexOf("?");
    const path = mark < 0 ? ask.url : ask.url.slice(0, mark);
    if (ask.method === "POST") return action(ask);
    if (ask.method !== "GET" && ask.method !== "HEAD") return { status: 405, headers: [["Allow", "GET, HEAD, POST"]], body: "Method Not Allowed" };
    const handler = API.get(path);
    if (handler !== undefined) {
      const search = mark < 0 ? "" : ask.url.slice(mark + 1);
      const { status, body } = handler((name) => query(search, name));
      return { status, headers: site.api, body };
    }
    const rsc = ask.headers["rsc"] !== undefined;
    const page = rsc ? undefined : site.dynamic.get(path);
    if (page !== undefined) return { status: 200, headers: page.headers, body: filled(path, page, ask.headers, requestId()) };
    const file = site.files.get(fileKey(path, rsc, ask.headers["next-router-segment-prefetch"]?.toString()));
    if (file === undefined) return kept(404, site.missing);
    const { etag } = file;
    return etag !== undefined && ask.headers["if-none-match"] === etag ? { status: 304, headers: [["ETag", etag]], body: "" } : kept(200, file);
  };
}
