function consume(a, b) { return a + b; }
function run(n) {
    const frame = [7, n];
    return consume(frame[0], frame[1]);
}
console.log(run(process.argv[2] ? 19 : 17));
