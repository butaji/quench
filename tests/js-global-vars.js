// script
// A var in a global eval belongs to the global object itself, also when a prototype has the name.
(0, eval)("var toString; var valueOf = 5; var fresh; function isPrototypeOf() { return 7; }");
const own = n => Object.prototype.hasOwnProperty.call(globalThis, n);
print(own("toString"), typeof toString, own("valueOf"), valueOf, own("fresh"), own("isPrototypeOf"), isPrototypeOf());
print(delete globalThis.valueOf, typeof valueOf, delete globalThis.toString, typeof toString);
(0, eval)("var fresh = 1; var fresh;"); print(fresh, delete globalThis.fresh, typeof fresh);
Object.defineProperty(globalThis, "locked", { value: 1, configurable: false, writable: false }); (0, eval)("var locked;"); print(locked);
const d = Object.getOwnPropertyDescriptor(globalThis, "isPrototypeOf"); print(d.writable, d.enumerable, d.configurable); delete globalThis.isPrototypeOf;
