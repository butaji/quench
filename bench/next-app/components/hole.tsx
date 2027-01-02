import { cookies, headers } from "next/headers";
import { createElement, Fragment, type ReactNode } from "react";
import { CART } from "@/lib/cart";
import { isList, type Tree } from "@/lib/element";
import { HOLES } from "@/lib/holes";

function node(tree: Tree): ReactNode {
  if (typeof tree === "string") return tree;
  if (isList(tree)) return createElement(Fragment, null, ...tree.map(node));
  const { type, key, children } = tree;
  return createElement(type, { ...(key === null ? {} : { key }), children: isList(children) ? children.map(node) : node(children) });
}

// Dynamic: rendered per request and streamed into the static shell.
export async function Hole({ of }: { of: string }) {
  const hole = HOLES.get(of);
  if (hole === undefined) throw new Error(`lib/holes.ts has no hole for ${of}`);
  const visitor = { language: (await headers()).get("accept-language") ?? undefined, cart: (await cookies()).get(CART)?.value };
  return node(hole(visitor));
}
