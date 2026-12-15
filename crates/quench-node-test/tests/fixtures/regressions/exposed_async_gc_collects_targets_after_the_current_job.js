// flags: --no-warnings --expose-gc
(async () => {
  let weak;
  (() => { const target = {}; weak = new WeakRef(target); })();
  await gc({ execution: 'async' });
  console.log('weak', weak.deref() === undefined);

  const controller = new AbortController();
  const sourceSignal = controller.signal;
  AbortSignal.any([sourceSignal]);
  const dependentsKey = Object.getOwnPropertySymbols(sourceSignal).find(
    (key) => key.toString() === 'Symbol(kDependantSignals)',
  );
  for (let index = 0; index < 10; index++) AbortSignal.any([sourceSignal]);
  await gc({ execution: 'async' });
  await new Promise(setImmediate);
  console.log('dependents', sourceSignal[dependentsKey].size);
})().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
