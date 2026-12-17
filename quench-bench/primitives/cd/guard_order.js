function alloc(n) { return {n}; }

function grow(v) {
    if (v.storage.n < v.last) return alloc(2 * v.storage.n).n;
    return 24;
}

const n = process.argv[2] ? 13 : 1073741824;
console.log(grow({last: 14, storage: {n}}));
