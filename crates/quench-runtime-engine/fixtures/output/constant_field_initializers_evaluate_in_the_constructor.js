// forms: Specialized
// Literal and literal-container initializers evaluate inline: order, signed zero, fresh
// containers per instance, `__proto__` keys, setters on the prototype and derived classes.

      const out = [];
      let order = [];
      const key = (k) => (order.push(k), k);
      class Base { constructor() { out.push(Object.keys(this).join("+")); } }
      class A extends Base {
        n = -0; s = "str"; b = !0; u = void 0; arr = [1, "two", null]; obj = { a: 1, "b-c": 2, __proto__: null };
        [key("computed")] = 5; later = this.n; #p = 7; e = [];
        constructor(x) { super(); this.x = x; }
        get p() { return this.#p; }
      }
      class B { set s(v) { out.push("setter"); } }
      class C extends B { s = 1; }
      class D { y = 1; constructor(y) { out.push(this.y); } }
      for (let i = 0; i < 3; i++) {
        const a = new A(i), a2 = new A(i);
        out.push(Object.is(a.n, -0), a.s, a.b, a.u, a.arr.join("/"), a.arr !== a2.arr, a.e !== a2.e, Object.getPrototypeOf(a.obj) === null, a.obj["b-c"]);
        out.push(Object.keys(a).join(","), a.computed, Object.is(a.later, -0), a.p, Object.getOwnPropertyDescriptor(a, "s").writable);
        const c = new C(); out.push(c.s, Object.getOwnPropertyNames(c).join());
        out.push(new D(5).y);
      }
      out.push(order.join());
      print(out.join("|"));
    
// expect: ||true|str|true||1/two/|true|true|true|2|n,s,b,u,arr,obj,computed,later,e,x|5|true|7|true|1|s|1|1|||true|str|true||1/two/|true|true|true|2|n,s,b,u,arr,obj,computed,later,e,x|5|true|7|true|1|s|1|1|||true|str|true||1/two/|true|true|true|2|n,s,b,u,arr,obj,computed,later,e,x|5|true|7|true|1|s|1|1|computed
