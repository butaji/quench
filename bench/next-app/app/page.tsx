import Image from "next/image";
import { headers } from "next/headers";
import { Suspense } from "react";
import { ProductGrid } from "@/components/product-grid";
import { cachedPage } from "@/lib/cached";

// Dynamic: rendered per request and streamed into the static shell.
async function Greeting() {
  const language = (await headers()).get("accept-language")?.split(",")[0] ?? "en";
  return <p>Prices shown for {language}</p>;
}

export default async function Home() {
  const { items } = await cachedPage(0, 12);
  return (
    <>
      <Image src="/hero.svg" alt="" width={960} height={240} priority unoptimized />
      <h1>Reference shop</h1>
      <Suspense fallback={<p>Loading prices</p>}><Greeting /></Suspense>
      <ProductGrid items={items} />
    </>
  );
}
