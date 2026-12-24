// These integer keys share bucket zero for every capacity through 256.
const keys = [
  2343, 2565, 2584, 2674, 3270, 3520, 3626, 3634, 4202,
  4551, 5130, 5476, 5501, 5601, 5653, 6274, 6419, 6944,
  7163, 7211, 7556, 8122, 8434, 8896, 8960, 9239, 9374,
  10012, 10111, 10263, 10271, 10618, 10856, 11002, 11032, 11063,
  11214, 11825, 11986, 12744, 12846, 13319, 13386, 13405, 13520,
  13652, 13869, 13880, 13929, 14235, 14598, 15187, 15958, 16089,
];
const obj = {};
for (let i = 0; i < 52; i++) obj[keys[i]] = i;
for (let i = 0; i < 52; i += 3) delete obj[keys[i]];
for (let i = 0; i < keys.length; i++) {
  const live = i < 52 && i % 3 !== 0;
  if (Object.hasOwn(obj, keys[i]) !== live || obj[keys[i]] !== (live ? i : undefined))
    throw Error("collision lookup " + i);
}
obj[keys[51]] = 7;
obj[keys[52]] = 8;
if (obj[keys[51]] !== 7 || obj[keys[52]] !== 8 || keys[53] in obj) throw Error("collision update");
console.log("dictionary misses ok");
