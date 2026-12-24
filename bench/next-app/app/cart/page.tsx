import type { Metadata } from "next";
import { Suspense } from "react";
import { Hole } from "@/components/hole";

export const metadata: Metadata = { title: "Cart" };

export default function Cart() {
  return (
    <>
      <h1>Cart</h1>
      <Suspense fallback={<p>Loading your cart</p>}><Hole of="/cart" /></Suspense>
    </>
  );
}
