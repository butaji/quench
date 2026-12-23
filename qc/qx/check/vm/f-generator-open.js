function* g() { yield 1; } const all = []; for (let i = 0; i < 2000; i++) { let x = g(); x.next(); all.push(x); } for (const x of all) x.next(); print('ok');
