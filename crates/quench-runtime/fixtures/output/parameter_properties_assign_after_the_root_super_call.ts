class Base { constructor(readonly a: number) {} }
class Child extends Base { constructor(a: number, private b: string) { super(a * 2); } show() { return this.a + this.b; } }
class Plain { constructor(public x = 1, protected y?: string) {} }
console.log([new Child(2, "x").show(), new Plain().x, Object.keys(new Plain(3, "q")).join()].join(" "));
// expect: 4x 1 x,y
