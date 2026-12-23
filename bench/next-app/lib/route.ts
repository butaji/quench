import type { NextRequest } from "next/server";
import { API, type ApiPath } from "./handlers.ts";

/** The handler of PATH as a Next route. */
export function route(path: ApiPath): (request: NextRequest) => Promise<Response> {
  return async (request) => {
    const params = request.nextUrl.searchParams;
    const { status, body } = API[path]((name) => params.get(name));
    return new Response(body, { status, headers: { "content-type": "application/json" } });
  };
}
