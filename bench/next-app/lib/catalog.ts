// The domain of the app: pure TypeScript, no framework and no platform calls. Pages, route handlers and Quench all run this file.
export type Category = "audio" | "desk" | "light" | "travel";

export interface Product {
  readonly id: number;
  readonly slug: string;
  readonly name: string;
  readonly category: Category;
  readonly cents: number;
  readonly stock: number;
  readonly words: readonly string[];
}

export interface Hit {
  readonly product: Product;
  readonly score: number;
}

export interface Page<T> {
  readonly items: readonly T[];
  readonly total: number;
  readonly next: number | null;
}

const CATEGORIES: readonly Category[] = ["audio", "desk", "light", "travel"];
const MAKERS: readonly string[] = ["Alder", "Birch", "Cedar", "Dune", "Ember", "Fjord", "Grove", "Harbor"];
const THINGS: readonly string[] = ["Speaker", "Lamp", "Stand", "Case", "Mat", "Clock", "Charger", "Bottle", "Tray"];

function at<T>(items: readonly T[], index: number): T {
  const item = items[index % items.length];
  if (item === undefined) throw new RangeError("at: the list is empty");
  return item;
}

function make(id: number): Product {
  const maker = at(MAKERS, id * 7);
  const thing = at(THINGS, id * 5);
  const category = at(CATEGORIES, id);
  const name = maker + " " + thing + " " + String(id);
  return {
    id,
    slug: name.toLowerCase().split(" ").join("-"),
    name,
    category,
    cents: 900 + ((id * 7919) % 24000),
    stock: (id * 31) % 17,
    words: [maker.toLowerCase(), thing.toLowerCase(), category, String(id)],
  };
}

function build(count: number): readonly Product[] {
  const out: Product[] = [];
  for (let id = 1; id <= count; id++) out.push(make(id));
  return out;
}

export const PRODUCTS: readonly Product[] = build(500);

export function byId(id: number): Product | undefined {
  return Number.isInteger(id) && id >= 1 ? PRODUCTS[id - 1] : undefined;
}

export function price(cents: number): string {
  const rest = cents % 100;
  return "$" + String((cents - rest) / 100) + "." + (rest < 10 ? "0" : "") + String(rest);
}

export function page(from: number, size: number): Page<Product> {
  const start = Math.max(0, Math.min(from, PRODUCTS.length));
  const end = Math.min(start + size, PRODUCTS.length);
  return { items: PRODUCTS.slice(start, end), total: PRODUCTS.length, next: end < PRODUCTS.length ? end : null };
}

function score(product: Product, terms: readonly string[]): number {
  let sum = 0;
  for (const term of terms) {
    let best = 0;
    for (const word of product.words) {
      if (word === term) best = Math.max(best, 3);
      else if (word.startsWith(term)) best = Math.max(best, 2);
      else if (word.includes(term)) best = Math.max(best, 1);
    }
    if (best === 0) return 0;
    sum += best;
  }
  return sum;
}

export function search(query: string, limit: number): Page<Hit> {
  const terms = query.toLowerCase().split(" ").filter((term) => term.length > 0);
  const hits: Hit[] = [];
  if (terms.length > 0) {
    for (const product of PRODUCTS) {
      const points = score(product, terms);
      if (points > 0) hits.push({ product, score: points });
    }
  }
  hits.sort((a, b) => b.score - a.score || a.product.id - b.product.id);
  return { items: hits.slice(0, limit), total: hits.length, next: hits.length > limit ? limit : null };
}
