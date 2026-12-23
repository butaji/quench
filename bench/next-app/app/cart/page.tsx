import type { Metadata } from "next";
import { cookies } from "next/headers";
import { Suspense } from "react";
import { byId, price } from "@/lib/catalog";
import { readCart } from "@/lib/cart";

export const metadata: Metadata = { title: "Cart" };

async function Lines() {
  const ids = readCart((await cookies()).get("cart")?.value);
  const products = ids.map(byId).filter((product) => product !== undefined);
  if (products.length === 0) return <p>Your cart is empty.</p>;
  return (
    <>
      <ul>{products.map((product, i) => <li key={i}>{product.name}: {price(product.cents)}</li>)}</ul>
      <p>Total: {price(products.reduce((sum, product) => sum + product.cents, 0))}</p>
    </>
  );
}

export default function Cart() {
  return (
    <>
      <h1>Cart</h1>
      <Suspense fallback={<p>Loading your cart</p>}><Lines /></Suspense>
    </>
  );
}
