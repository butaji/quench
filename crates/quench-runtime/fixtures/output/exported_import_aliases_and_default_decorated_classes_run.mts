function tag(c: any) { console.log("tag " + c.name); return c; }
namespace Outer { export namespace Inner { export const v = 4; } }
export import alias = Outer.Inner;
@tag
export default class Service { hi() { return "hi"; } }
console.log([alias.v, new Service().hi()].join(" "));
// expect: tag Service
// expect: 4 hi
