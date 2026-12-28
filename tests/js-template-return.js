// A function whose answer is a template of one value returns its text, whatever parameters it has.
const m = { a: 1, z: "q" };
const one = (k) => `${m[k]}`;
const two = (x, k) => `${m[k]}`;
const all = [one("a"), two(0, "z"), "xay".replace(/(a)/g, (x, k) => `${m[k]}`), ((k) => `${k}`)(7)];
if (all.join() !== "1,q,x1y,7") throw new Error(all.join());
