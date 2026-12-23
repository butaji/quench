import type { NextRequest } from "next/server";
import { searchReply } from "@/lib/handlers";

export async function GET(request: NextRequest): Promise<Response> {
  const query = request.nextUrl.searchParams;
  const { status, body } = searchReply(query.get("q"), query.get("limit"));
  return new Response(body, { status, headers: { "content-type": "application/json" } });
}
