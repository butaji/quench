const buffer = new ArrayBuffer(8);
const view = new DataView(buffer);
view.setInt32(0, 0x01020304);
console.log(view.getInt32(-0), view.getInt32(-0.1), view.getInt32(-0.99999));
console.log(new Int8Array(buffer, -0.1).byteOffset);
console.log(Object.is(Math.trunc(-0.1), -0), Object.is(Math.trunc(-0), -0));
