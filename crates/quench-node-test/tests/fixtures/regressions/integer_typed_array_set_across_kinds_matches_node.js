const kinds = [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array];
const values = [0, 1, -1, 127, -128, 255, 256, -32768, 65535, 2147483647, -2147483648];
const lines = [];
for (const From of kinds) {
  const source = From.from(values);
  for (const To of kinds) {
    const target = new To(values.length + 1);
    target.set(source, 1);
    lines.push(`${From.name}>${To.name}:${Array.from(target).join(",")}`);
  }
}
console.log(lines.join("\n"));
