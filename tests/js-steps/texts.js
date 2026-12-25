const rest = { b: 1 };
console.log(`${"a-b-c".replace(/-(\w)/g, (_, c) => c.toUpperCase())} ${typeof rest?.d} ${2 ** 10 | 1} ${0.1 + 0.2}`);
