export interface Box { w: number; h: number }
export type Area = number;
export const area = (b: Box): Area => b.w * b.h;
export default class Shape { constructor(public box: Box) {} get area(): number { return area(this.box); } }
export function* sizes(n: number) { for (let i = 1; i <= n; i++) yield { w: i, h: i + 1 }; }
(globalThis as { loads?: string }).loads = ((globalThis as { loads?: string }).loads ?? "") + "shapes ";
