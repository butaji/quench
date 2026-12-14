// A read-only indexed input may change between calls to the same hot loop.
function weighted(input) {
    let result = 0;
    for (let i = 0; i < 8; ++i) result += input[i] * (i + 1);
    return result;
}

const array = [1, 2, 3, 4, 5, 6, 7, 8];
const typed = new Uint8Array(array);
for (const input of ["87654321", array, "87654321", typed, "87654321"]) {
    let total = 0;
    for (let j = 0; j < 512; ++j) total += weighted(input);
    console.log(total);
}
