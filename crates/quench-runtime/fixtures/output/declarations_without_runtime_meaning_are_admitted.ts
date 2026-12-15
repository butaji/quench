interface Point { x: number }
type Alias = Point | string;
declare const ambient: number;
declare function external(): void;
declare namespace Types { const t: number; }
function pick(value: string): string;
function pick(value: number): number;
function pick(value: any) { return value; }
abstract class Base {
    abstract area(): number;
    abstract readonly name: string;
    declare tag: string;
    [key: string]: unknown;
    describe() { return this.area(); }
}
class Square extends Base { name = "sq"; constructor(private side: number) { super(); } area(): number; area() { return this.side ** 2; } }
function local() { interface Inner { y: number } type T = number; const v: T = 2; return v; }
const box: { v?: number } = { v: 1 };
let count: number | undefined = 1;
(box as any).v = 2; box.v!++; count! += 4; (<number>count) *= 2;
console.log([pick(1), pick("s"), new Square(3).describe(), local(), "tag" in new Square(1), box.v, count].join(" "));
// expect: 1 s 9 2 false 3 10
