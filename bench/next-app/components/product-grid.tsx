import Link from "next/link";
import { price, type Product } from "@/lib/catalog";

export function ProductGrid({ items }: { items: readonly Product[] }) {
  return (
    <ul className="grid">
      {items.map((product) => (
        <li key={product.id}>
          <Link href={`/products/${product.id}`} prefetch={false}>{product.name}</Link>
          <p>{price(product.cents)}</p>
          <small>{product.stock > 0 ? `${product.stock} in stock` : "Sold out"}</small>
        </li>
      ))}
    </ul>
  );
}
