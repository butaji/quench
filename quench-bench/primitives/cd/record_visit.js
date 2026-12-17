const n = process.argv[2] ? 26 : 24;
const aircraft = {callsign: n};
function consume(a) { return a.callsign; }
function run(a) {
    const frame = [a];
    return consume(frame[0]);
}
console.log(run(aircraft));
