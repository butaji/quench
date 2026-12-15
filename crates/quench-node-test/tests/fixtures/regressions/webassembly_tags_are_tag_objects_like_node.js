const bytes = new Uint8Array([0,97,115,109,1,0,0,0,1,5,1,96,1,127,0,13,3,1,0,0,7,5,1,1,116,4,0]);
const exported = new WebAssembly.Instance(new WebAssembly.Module(bytes), {}).exports.t;
for (const tag of [exported, new WebAssembly.Tag({ parameters: ['i32'] }), WebAssembly.JSTag]) {
  console.log(tag instanceof WebAssembly.Tag, Object.getPrototypeOf(tag) === WebAssembly.Tag.prototype, String(tag));
}
