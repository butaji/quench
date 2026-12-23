// The route handlers without the framework around them, by path: app/api and the host both serve these.
import { page, search } from "./catalog.ts";
import { PRODUCTS, SEARCH } from "./paths.ts";

export interface Reply {
  readonly status: number;
  readonly body: string;
}
export type Query = (name: string) => string | null;
export type Handler = (query: Query) => Reply;

function whole(text: string | null, fallback: number, max: number): number {
  if (text === null) return fallback;
  const n = Number(text);
  return Number.isInteger(n) && n >= 0 ? Math.min(n, max) : fallback;
}

function json(status: number, value: object): Reply {
  const body = JSON.stringify(value);
  if (body === undefined) throw new TypeError("a reply needs a value JSON has");
  return { status, body };
}

function searched(query: Query): Reply {
  const q = query("q");
  if (q === null || q.length > 100) return json(400, { error: "q is required, at most 100 characters" });
  return json(200, search(q, whole(query("limit"), 20, 100)));
}

function listed(query: Query): Reply {
  return json(200, page(whole(query("from"), 0, 1_000_000), whole(query("size"), 24, 100)));
}

export const API: ReadonlyMap<string, Handler> = new Map([[SEARCH, searched], [PRODUCTS, listed]]);
