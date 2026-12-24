import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { AddToCart } from "@/components/add-to-cart";
import { cachedProduct } from "@/lib/cached";
import { PRODUCTS, price } from "@/lib/catalog";

type Props = { params: Promise<{ id: string }> };

// The best sellers are built ahead; the rest are rendered on their first visit and then cached.
export function generateStaticParams(): { id: string }[] {
  return PRODUCTS.slice(0, 50).map((product) => ({ id: String(product.id) }));
}

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const product = await cachedProduct(Number((await params).id));
  return { title: product?.name ?? "Not found" };
}

export default async function ProductPage({ params }: Props) {
  "use cache";
  const product = await cachedProduct(Number((await params).id));
  if (product === null) notFound();
  return (
    <article>
      <h1>{product.name}</h1>
      <p>{price(product.cents)}</p>
      <p>Category: {product.category}</p>
      <AddToCart id={product.id} disabled={product.stock === 0} />
    </article>
  );
}
