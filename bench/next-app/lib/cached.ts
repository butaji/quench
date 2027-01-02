import { cacheLife, cacheTag } from "next/cache";
import { byId, page, type Page, type Product } from "./catalog.ts";

export async function cachedPage(from: number, size: number): Promise<Page<Product>> {
  "use cache";
  cacheLife("hours");
  cacheTag("catalog");
  return page(from, size);
}

export async function cachedProduct(id: number): Promise<Product | null> {
  "use cache";
  cacheLife("days");
  cacheTag("catalog", `product-${id}`);
  return byId(id) ?? null;
}
