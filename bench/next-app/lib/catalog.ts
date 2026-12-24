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

interface Word {
  readonly text: string;
  readonly products: readonly Product[];
}

// The products of each distinct word: a search looks at a word once, however many products have it.
function indexed(products: readonly Product[]): readonly Word[] {
  const byText = new Map<string, Product[]>();
  for (const product of products) {
    for (const text of new Set(product.words)) {
      const known = byText.get(text);
      if (known === undefined) byText.set(text, [product]);
      else known.push(product);
    }
  }
  return [...byText].map(([text, found]) => ({ text, products: found }));
}

const WORDS: readonly Word[] = indexed(PRODUCTS);

// The best match of TERM in the words of each product that has one: 3 for a whole word, 2 for its start, 1 for a part.
function matches(term: string): ReadonlyMap<Product, number> {
  const best = new Map<Product, number>();
  for (const word of WORDS) {
    const at = word.text.indexOf(term);
    if (at < 0) continue;
    const points = at > 0 ? 1 : word.text.length === term.length ? 3 : 2;
    for (const product of word.products) {
      if ((best.get(product) ?? 0) < points) best.set(product, points);
    }
  }
  return best;
}

export function search(query: string, limit: number): Page<Hit> {
  const terms = query.toLowerCase().split(" ").filter((term) => term.length > 0);
  const [first, ...others] = terms.map(matches);
  const hits: Hit[] = [];
  for (const [product, points] of first ?? []) {
    let score = points;
    let all = true;
    for (const other of others) {
      const more = other.get(product);
      if (more === undefined) { all = false; break; }
      score += more;
    }
    if (all) hits.push({ product, score });
  }
  hits.sort((a, b) => b.score - a.score || a.product.id - b.product.id);
  return { items: hits.slice(0, limit), total: hits.length, next: hits.length > limit ? limit : null };
}
