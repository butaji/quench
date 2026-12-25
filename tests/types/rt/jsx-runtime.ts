export type Props = { readonly [k: string]: unknown };
export type Element = { readonly type: string; readonly props: Props; readonly key: string | null };
export type Node = string | number | boolean | null | undefined | Element | readonly Node[];
export const Fragment = (p: { readonly children?: Node }): Element => ({ type: "", props: p, key: null });
export function jsx<P extends Props>(type: string | ((props: P) => Element), props: P, key?: string): Element {
  return typeof type === "string" ? { type, props, key: key ?? null } : type(props);
}
export const jsxs = jsx;
