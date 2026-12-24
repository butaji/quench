"use client";
import { useState, useTransition } from "react";
import { addToCart } from "@/app/cart/actions";

export function AddToCart({ id, disabled }: { id: number; disabled: boolean }) {
  const [count, setCount] = useState<number | null>(null);
  const [pending, start] = useTransition();
  return (
    <button disabled={disabled || pending} onClick={() => start(async () => setCount(await addToCart(id)))}>
      {disabled ? "Sold out" : count === null ? "Add to cart" : `In cart: ${count}`}
    </button>
  );
}
