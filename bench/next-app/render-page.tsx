// A page rendered with the reference app's own component and catalog, for the C printer.
import { renderToString } from "react-dom/server.browser";
import { ProductGrid } from "@/components/product-grid";
import { page, PRODUCTS } from "@/lib/catalog";

const { items, total } = page(0, 12);
const pageView = (
  <main className="products">
    <h1>{total} products</h1>
    <input placeholder="Search" />
    <ProductGrid items={items} />
  </main>
);
console.log(renderToString(pageView));
