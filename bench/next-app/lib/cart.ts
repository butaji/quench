// The cart: product ids in one cookie.
import { byId } from "./catalog.ts";

export const CART = "cart";
const MOST = 50;

export function readCart(text: string | undefined): readonly number[] {
  if (text === undefined || text === "") return [];
  return text.split(".").map(Number).filter((id) => Number.isInteger(id) && id > 0).slice(0, MOST);
}

/** The cart of TEXT with product ID, as cookie text, and how many it holds. */
export function added(text: string | undefined, id: number): { readonly text: string; readonly count: number } {
  const ids = readCart(text);
  const next = byId(id) === undefined ? ids : [...ids, id].slice(-MOST);
  return { text: next.join("."), count: next.length };
}
