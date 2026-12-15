function leaf() { return leaf.caller; }
function indirectCaller() { return (0,eval)('leaf()'); }
print(indirectCaller() === null);
(async function asyncCaller() { print(leaf() === null); })();
print((function* generatorCaller() { yield leaf(); })().next().value === null);

// expect: true
// expect: true
// expect: true
