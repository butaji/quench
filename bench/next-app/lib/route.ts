import type { NextRequest } from "next/server";
import { API } from "./handlers.ts";

/** The handler of PATH as a Next route. */
export function route(path: string): (request: NextRequest) => Promise<Response> {
  const handler = API.get(path);
  if (handler === undefined) throw new Error(`lib/handlers.ts has no handler for ${path}`);
  return async (request) => {
    const params = request.nextUrl.searchParams;
    const { status, body } = handler((name) => params.get(name));
    return new Response(body, { status, headers: { "content-type": "application/json" } });
  };
}
