// The measurement loop every package workload shares: warm up, time `rounds`
// operations folded into a checksum, then keep operating (outside the checksum)
// until `minMs` have passed, so a fast operation is timed over a span the clock
// resolves; print one JSON record.
const rounds = Number(process.env.QUENCH_BENCH_ROUNDS || 5000);
const warmups = Number(process.env.QUENCH_BENCH_WARMUPS || 250);
const minMs = Number(process.env.QUENCH_BENCH_MIN_MS || 0);
const NANOS_PER_MS = 1e6;

const elapsedSince = (start) => Number(process.hrtime.bigint() - start) / NANOS_PER_MS;

function report(record, checksum, operations, elapsedMs) {
  console.log(JSON.stringify({
    ...record, rounds, warmups, checksum, operations, elapsedMs,
    operationsPerSecond: operations * 1000 / elapsedMs,
  }));
}

exports.runSync = (record, operation) => {
  for (let index = 0; index < warmups; index += 1) operation(index);
  let checksum = 0;
  const start = process.hrtime.bigint();
  let index = 0;
  for (; index < rounds; index += 1) checksum = (checksum + operation(index)) >>> 0;
  for (; elapsedSince(start) < minMs; index += 1) operation(index);
  report(record, checksum, index, elapsedSince(start));
};

exports.runAsync = async (record, operation) => {
  for (let index = 0; index < warmups; index += 1) await operation(index);
  let checksum = 0;
  const start = process.hrtime.bigint();
  let index = 0;
  for (; index < rounds; index += 1) checksum = (checksum + await operation(index)) >>> 0;
  for (; elapsedSince(start) < minMs; index += 1) await operation(index);
  report(record, checksum, index, elapsedSince(start));
};
