import type { Metadata } from "next";
import { ProductGrid } from "@/components/product-grid";
import { SearchLoader } from "@/components/search-loader";
import { cachedPage } from "@/lib/cached";

export const metadata: Metadata = { title: "Products" };

export default async function Products() {
  const { items, total } = await cachedPage(0, 100);
  return (
    <>
      <h1>{total} products</h1>
      <SearchLoader />
      <ProductGrid items={items} />
    </>
  );
}
