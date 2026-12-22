async function a(i) { await i; return i; }
const all = []; for (let i = 0; i < 500; i++) all.push(a(i)); Promise.all(all).then(() => print("ok"));
