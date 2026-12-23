import type { NextRequest } from "next/server";
import { productsReply } from "@/lib/handlers";

export async function GET(request: NextRequest): Promise<Response> {
  const query = request.nextUrl.searchParams;
  const { status, body } = productsReply(query.get("from"), query.get("size"));
  return new Response(body, { status, headers: { "content-type": "application/json" } });
}
