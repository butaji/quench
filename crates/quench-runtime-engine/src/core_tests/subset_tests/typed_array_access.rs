//! Language subset tests: typed array access.

use super::*;

#[test]
fn typed_array_index_sites_read_elements_before_array_probes() {
    // A `GetIndex` site that reads a typed array tries its element first
    // (`lane_get_index_typed`): an element, or `undefined` past the end or at a
    // non-integer canonical key, never the prototype's index property; a site that also
    // reads ordinary arrays still finds their prototype's elements.
    let source = r#"
const out = [];
class Bytes extends Uint8Array {}
Object.defineProperty(Uint8Array.prototype, "7", { get() { return "proto"; }, configurable: true });
Array.prototype[9] = "array-proto";
const read = (view, index) => view[index];
const views = [new Bytes([1, 2, 3]), new Float64Array([0.5, -1.25]), [10, 20], new Int16Array([-3, 4])];
for (let round = 0; round < 3; round++) {
  const row = [];
  for (const view of views) for (let index = 0; index < 10; index++) row.push(String(read(view, index)));
  row.push(String(read(views[0], "1")), String(read(views[0], "-0")), String(read(views[0], 1.5)));
  out.push(row.join(" "));
}
let sum = 0;
const mask = new Uint8Array([1, 2, 4, 8]);
const data = new Bytes(64).map((_, i) => i);
for (let i = 0; i < data.length; i++) sum += data[i] ^ mask[i & 3];
out.push(sum);
delete Uint8Array.prototype[7];
delete Array.prototype[9];
print(out.join("|"));
"#;
    let expected = [
        "1 2 3 undefined undefined undefined undefined undefined undefined undefined 0.5 -1.25 undefined undefined undefined undefined undefined undefined undefined undefined 10 20 undefined undefined undefined undefined undefined undefined undefined array-proto -3 4 undefined undefined undefined undefined undefined undefined undefined undefined 2 undefined undefined";
        3
    ]
    .join("|")
        + "|2064";
    assert_eq!(output(source), [expected]);
}

