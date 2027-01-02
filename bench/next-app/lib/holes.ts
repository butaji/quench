// The parts of / and /cart that depend on the request, once: components/hole.tsx gives them to React, lib/host.ts writes them itself.
import { readCart } from "./cart.ts";
import { byId, price } from "./catalog.ts";
import { h, type Tree } from "./element.ts";

export interface Visitor {
  readonly language: string | undefined;
  readonly cart: string | undefined;
}

function greeting(visitor: Visitor): Tree {
  return h("p", ["Prices shown for ", visitor.language?.split(",")[0] ?? "en"]);
}

function lines(visitor: Visitor): Tree {
  const products = readCart(visitor.cart).map(byId).filter((product) => product !== undefined);
  if (products.length === 0) return h("p", "Your cart is empty.");
  return [
    h("ul", products.map((product, i) => h("li", [product.name, ": ", price(product.cents)], String(i)))),
    h("p", ["Total: ", price(products.reduce((sum, product) => sum + product.cents, 0))]),
  ];
}

export const HOLES: ReadonlyMap<string, (visitor: Visitor) => Tree> = new Map([["/", greeting], ["/cart", lines]]);
