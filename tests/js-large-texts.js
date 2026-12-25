// The room of a large buffer or memory is all zero, also where an old one was.
const M = 1 << 20;
let bad = 0;
const used = (u) => { for (let i = 0; i < u.length; i += 509) if (u[i] !== 0) return 1; return u[u.length - 1] === 0 ? 0 : 1; };
for (let r = 0; r < 24; r++) {
  const u = new Uint8Array(M * (1 + r % 5) + (r * 4099) % 70000);
  bad += used(u); u.fill(0xAB);
  const junk = []; for (let i = 0; i < 5000; i++) junk.push({ i });
}
const m = new WebAssembly.Memory({ initial: 20 });
for (let r = 0; r < 8; r++) {
  const was = m.buffer.byteLength; new Uint8Array(m.buffer).fill(7); m.grow(9);
  const now = new Uint8Array(m.buffer); bad += used(now.subarray(was)); if (now[was - 1] !== 7) bad++;
}
console.log(bad === 0 ? "js large texts ok" : "js large texts bad " + bad);
