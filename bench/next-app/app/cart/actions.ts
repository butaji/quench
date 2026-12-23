"use server";
import { cookies } from "next/headers";
import { byId } from "@/lib/catalog";
import { readCart, writeCart } from "@/lib/cart";

export async function addToCart(id: number): Promise<number> {
  const jar = await cookies();
  const ids = readCart(jar.get("cart")?.value);
  const next = byId(id) === undefined ? ids : [...ids, id].slice(-50);
  jar.set("cart", writeCart(next), { httpOnly: true, sameSite: "lax", path: "/" });
  return next.length;
}
