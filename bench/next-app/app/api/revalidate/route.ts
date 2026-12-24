import { revalidateTag } from "next/cache";
import type { NextRequest } from "next/server";

export async function POST(request: NextRequest): Promise<Response> {
  const secret = process.env.REVALIDATE_SECRET;
  if (secret === undefined || request.headers.get("x-secret") !== secret) return new Response(null, { status: 401 });
  revalidateTag("catalog", "max");
  return new Response(null, { status: 204 });
}
