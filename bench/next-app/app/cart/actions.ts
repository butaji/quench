"use server";
import { cookies } from "next/headers";
import { added, CART } from "@/lib/cart";

export async function addToCart(id: number): Promise<number> {
  const jar = await cookies();
  const cart = added(jar.get(CART)?.value, id);
  jar.set(CART, cart.text, { httpOnly: true, sameSite: "lax", path: "/" });
  return cart.count;
}
