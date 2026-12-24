import { NextResponse } from "next/server";

export function proxy(): NextResponse {
  const reply = NextResponse.next();
  reply.headers.set("x-content-type-options", "nosniff");
  return reply;
}

export const config = { matcher: ["/cart"] };
