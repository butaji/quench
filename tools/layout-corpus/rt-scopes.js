// The same inherited settings as rt-scopes.lua, with explicit null for absence.
"use strict";
const scopes = [null];
for (let i = 1; i <= 255; ++i) {
    scopes.push({parent: scopes[i >> 1], setting: i % 5 === 0 ? i % 11 : null});
}
function resolve(scope) {
    while (scope !== null) {
        if (scope.setting !== null) return scope.setting;
        scope = scope.parent;
    }
    return 17;
}
function scan() {
    let total = 0;
    for (let i = 1; i < scopes.length; ++i) total += resolve(scopes[i]);
    return total;
}
let sum = 0;
for (let i = 0; i < 32; ++i) sum += scan();
console.log(sum);
