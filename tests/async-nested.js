const bad = async () => { throw 'q'; };
(async () => { try { await bad(); } catch (e) { console.log('caught', e); } })();
(async () => { await bad(); })().catch(e => console.log('given', e));
function* g() { try { (function* () { throw 1; })().next(); } catch (e) {} yield 2; }
console.log(g().next().value);
