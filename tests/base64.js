for (const s of ['', 'QQ==', 'QUI=', 'QUJD', 'QU JD\nRA==', '+/+/', 'QUJDRA'])
  console.log(Uint8Array.fromBase64(s).join());
try { Uint8Array.fromBase64('Q*=='); } catch (e) { console.log(e.name); }
const b = new Uint8Array(5000).map((_, i) => i * 7), t = b.toBase64();
console.log(t.length, t.slice(-8), Uint8Array.fromBase64(t).every((x, i) => x === b[i]));
