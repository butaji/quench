function sorRun(M, N, numIterations) {
  const omega = 1.25;
  const omegaOverFour = omega * 0.25;
  const oneMinusOmega = 1.0 - omega;
  const G = new Array(M);
  for (let i = 0; i < M; i++) {
    const row = new Array(N);
    for (let j = 0; j < N; j++) {
      row[j] = (((i + 1) * 31 + (j + 1) * 17) % 97) * 0.01;
    }
    G[i] = row;
  }
  const Mm1 = M - 1;
  const Nm1 = N - 1;
  for (let p = 0; p < numIterations; p++) {
    for (let i = 1; i < Mm1; i++) {
      const Gi = G[i];
      const Gim1 = G[i - 1];
      const Gip1 = G[i + 1];
      for (let j = 1; j < Nm1; j++) {
        Gi[j] = omegaOverFour * (Gim1[j] + Gip1[j] + Gi[j - 1] + Gi[j + 1]) + oneMinusOmega * Gi[j];
      }
    }
  }
  let sum = 0.0;
  for (let i = 0; i < M; i++) {
    const row = G[i];
    for (let j = 0; j < N; j++) sum += row[j];
  }
  return sum;
}

console.log(sorRun(80, 80, 300).toFixed(9));
