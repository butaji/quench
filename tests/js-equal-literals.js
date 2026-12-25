// === with a literal is decided when the program is compiled: null, true, false and numbers on either side
const values = [0, -0, 0.5, -1, 1, NaN, 1 / 0, "0", "", null, undefined, true, false, 0n, 1n, {}, [], 2 ** 53];
const show = (...bits) => bits.map((b) => (b ? 1 : 0)).join("");
for (const v of values)
  console.log(show(v === 0, v !== 0, 0 === v, v === -1, v === 0.5, -0 === v, v === 9007199254740992),
    show(v === null, null !== v, v === true, false === v, v !== false), show(...values.map((w) => v === w)));
