// The bodies of the route handlers, without the framework around them.
import { page, search } from "./catalog.ts";

export interface Reply {
  readonly status: number;
  readonly body: string;
}

function whole(text: string | null, fallback: number, max: number): number {
  if (text === null) return fallback;
  const n = Number(text);
  return Number.isInteger(n) && n >= 0 ? Math.min(n, max) : fallback;
}

export function searchReply(q: string | null, limit: string | null): Reply {
  if (q === null || q.length > 100) return { status: 400, body: JSON.stringify({ error: "q is required, at most 100 characters" }) };
  return { status: 200, body: JSON.stringify(search(q, whole(limit, 20, 100))) };
}

export function productsReply(from: string | null, size: string | null): Reply {
  return { status: 200, body: JSON.stringify(page(whole(from, 0, 1_000_000), whole(size, 24, 100))) };
}
