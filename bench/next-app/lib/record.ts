// What record.ts at the root keeps of a build, and its reader. A field that is missing or of another type fails the start.
const KINDS = ["html", "model", "id", "size", "total"] as const;
export type HoleKind = (typeof KINDS)[number];
export type Headers = Readonly<Record<string, string>>;

/** A page Next completes per request: its recorded reply is FIXED[0] HOLES[0] FIXED[1] HOLES[1] ... */
export interface PageRecord {
  readonly headers: Headers;
  readonly fixed: readonly string[];
  readonly holes: readonly HoleKind[];
  readonly rowBytes: number;
  readonly allBytes: number;
}

/** A reply Next gives unchanged: its headers and the file that is its body. */
export interface FileRecord {
  readonly headers: Headers;
  readonly etag: string | undefined;
  readonly disk: string;
}

/** The server action: its id, its headers, and its cookie around the cart. */
export interface ActionRecord {
  readonly id: string;
  readonly headers: Headers;
  readonly before: string;
  readonly after: string;
}

export interface SiteRecord {
  readonly build: string;
  readonly action: ActionRecord;
  readonly api: Headers;
  readonly missing: FileRecord;
  readonly dynamic: ReadonlyMap<string, PageRecord>;
  /** By fileKey. */
  readonly files: ReadonlyMap<string, FileRecord>;
}

/** The three replies a path has: the file or page, its React data (RSC), and one segment of that. */
export function fileKey(path: string, rsc: boolean, segment: string | undefined): string {
  return !rsc ? path : segment === undefined ? path + " rsc" : path + " rsc " + segment;
}

function fields(value: unknown): ReadonlyMap<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw new TypeError("the record needs an object here");
  return new Map<string, unknown>(Object.entries(value));
}

function string(value: unknown): string {
  if (typeof value !== "string") throw new TypeError("the record needs a string here");
  return value;
}

function number(value: unknown): number {
  if (typeof value !== "number") throw new TypeError("the record needs a number here");
  return value;
}

function list(value: unknown): readonly unknown[] {
  if (!Array.isArray(value)) throw new TypeError("the record needs a list here");
  return value;
}

function kind(value: unknown): HoleKind {
  const known = KINDS.find((name) => name === value);
  if (known === undefined) throw new TypeError("the record has an unknown hole");
  return known;
}

function mapped<T>(value: unknown, read: (item: unknown) => T): ReadonlyMap<string, T> {
  const out = new Map<string, T>();
  for (const [name, item] of fields(value)) out.set(name, read(item));
  return out;
}

function headersOf(value: unknown): Headers {
  const out: Record<string, string> = {};
  for (const [name, text] of mapped(value, string)) out[name] = text;
  return out;
}

export function siteRecord(text: string): SiteRecord {
  const value: unknown = JSON.parse(text);
  const at = fields(value);
  // Replies share their headers, so the record holds each set once and a reply its number.
  const sets = list(at.get("headers")).map(headersOf);
  const headers = (index: unknown): Headers => {
    const set = sets[number(index)];
    if (set === undefined) throw new RangeError("the record has no such headers");
    return set;
  };
  const file = (item: unknown): FileRecord => {
    const [set, tag, disk] = list(item);
    const etag = tag === null ? undefined : string(tag);
    return { headers: etag === undefined ? headers(set) : { ...headers(set), ETag: etag }, etag, disk: string(disk) };
  };
  const page = (item: unknown): PageRecord => {
    const of = fields(item);
    return { headers: headers(of.get("headers")), fixed: list(of.get("fixed")).map(string), holes: list(of.get("holes")).map(kind), rowBytes: number(of.get("rowBytes")), allBytes: number(of.get("allBytes")) };
  };
  const action = fields(at.get("action"));
  return {
    build: string(at.get("build")),
    action: { id: string(action.get("id")), headers: headers(action.get("headers")), before: string(action.get("before")), after: string(action.get("after")) },
    api: headers(at.get("api")),
    missing: file(at.get("missing")),
    dynamic: mapped(at.get("dynamic"), page),
    files: mapped(at.get("files"), file),
  };
}
