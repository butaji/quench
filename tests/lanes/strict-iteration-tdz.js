"use strict";
// Strict block bindings a closure captures: after the activation makes its environment, each
// iteration's InitializeTdz reopens the binding's dead zone there, not in the frame's stale local.
function direct(k) {
  const out = [];
  for (let i = 0; i < 3; i++) {
    try { out.push(early); } catch (e) { out.push(e.constructor.name); }
    let early = i + k;
    const g = () => early;
    out.push(g());
  }
  return out.join(',');
}
function viaClosure(k) {
  const out = [];
  for (let i = 0; i < 3; i++) {
    const read = () => { try { return early; } catch (e) { return e.constructor.name; } };
    out.push(read());
    let early = i + k;
    out.push(read());
  }
  return out.join(',');
}
for (let n = 0; n < 3; n++) console.log(direct(n), viaClosure(n));
