const bytes = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0, 1, 6, 1, 96, 1, 127, 1, 127, 3, 2, 1, 0, 5, 3, 1, 0, 1, 7, 8, 1, 4, 102, 108, 105, 112, 0, 0, 10, 27, 1, 25, 0, 65, 0, 32, 0, 54, 2, 0, 65, 4, 65, 0, 42, 2, 0, 140, 56, 2, 0, 65, 4, 40, 2, 0, 11]);
const {flip} = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports;
// Include both zeros, a subnormal, infinities and NaNs with nonzero payloads.
const inputs = [0, -2147483648, 1, 0x7f800000, 0xff800000, 0x7fa01234, 0xffc05678, -1];
for (let i = 0; i < 256; ++i) {
    const word = inputs[i % inputs.length];
    if (flip(word) !== (word ^ 0x80000000)) throw new Error("lost payload " + word);
}
console.log("ok");
