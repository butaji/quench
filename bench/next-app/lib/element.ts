// The two forms React's server gives a tree of plain elements: HTML, and the model row the browser's React reads.
export interface Element {
  readonly type: string;
  readonly key: string | null;
  readonly children: Tree;
}
export type Tree = string | Element | readonly (string | Element)[];

export function h(type: string, children: Tree, key: string | null = null): Element {
  return { type, key, children };
}

const ENTITIES: ReadonlyMap<string, string> = new Map([["&", "&amp;"], ["<", "&lt;"], [">", "&gt;"], ['"', "&quot;"], ["'", "&#x27;"]]);

export function isList(tree: Tree): tree is readonly (string | Element)[] {
  return Array.isArray(tree);
}

function text(value: string): string {
  return value.replace(/[&<>"']/g, (c) => ENTITIES.get(c) ?? c);
}

export function html(tree: Tree): string {
  if (typeof tree === "string") return text(tree);
  if (!isList(tree)) return "<" + tree.type + ">" + html(tree.children) + "</" + tree.type + ">";
  let out = "";
  let afterText = false;
  for (const node of tree) {
    if (node === "") continue;
    const isText = typeof node === "string";
    out += (afterText && isText ? "<!-- -->" : "") + html(node);
    afterText = isText;
  }
  return out;
}

export function model(tree: Tree): string {
  if (typeof tree === "string") return JSON.stringify(tree.startsWith("$") ? "$" + tree : tree);
  if (isList(tree)) return "[" + tree.map((node) => model(node)).join(",") + "]";
  const key = tree.key === null ? "null" : JSON.stringify(tree.key);
  return '["$",' + JSON.stringify(tree.type) + "," + key + ',{"children":' + model(tree.children) + "}]";
}

/** VALUE as it stands inside a string of an inline script. */
export function inScript(value: string): string {
  return JSON.stringify(value).slice(1, -1).replace(/[&<>\u2028\u2029]/g, (c) => "\\u" + c.charCodeAt(0).toString(16).padStart(4, "0"));
}

export function utf8Length(value: string): number {
  let n = 0;
  for (const c of value) {
    const code = c.codePointAt(0) ?? 0;
    n += code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
  }
  return n;
}
