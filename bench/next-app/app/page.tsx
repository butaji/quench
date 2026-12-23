import Image from "next/image";
import { Suspense } from "react";
import { Hole } from "@/components/hole";
import { ProductGrid } from "@/components/product-grid";
import { cachedPage } from "@/lib/cached";

export default async function Home() {
  const { items } = await cachedPage(0, 12);
  return (
    <>
      <Image src="/hero.svg" alt="" width={960} height={240} priority unoptimized />
      <h1>Reference shop</h1>
      <Suspense fallback={<p>Loading prices</p>}><Hole of="/" /></Suspense>
      <ProductGrid items={items} />
    </>
  );
}
