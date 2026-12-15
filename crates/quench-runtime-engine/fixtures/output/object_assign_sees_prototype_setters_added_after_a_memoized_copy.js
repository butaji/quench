// forms: Specialized
      const check = (actual, expected, label) => { if (actual !== expected) throw Error(label + ': ' + actual); };
      const proto = {};
      const src = { a: 1, b: 2 };
      for (let i = 0; i < 4; i++) check(Object.assign(Object.create(proto), src).a, 1, 'primed');
      let hits = 0;
      Object.defineProperty(proto, 'a', { set(value) { hits += value; }, configurable: true });
      const target = Object.assign(Object.create(proto), src);
      check(hits, 1, 'setter called');
      check(Object.prototype.hasOwnProperty.call(target, 'a'), false, 'setter kept the key off the target');
      check(target.b, 2, 'other key copied');
      delete proto.a;
      Object.defineProperty(proto, 'b', { value: 0, writable: false, configurable: true });
      let threw = false;
      try { Object.assign(Object.create(proto), src); } catch (error) { threw = error instanceof TypeError; }
      check(threw, true, 'read-only inherited key throws');
      delete proto.b;
      check(Object.assign(Object.create(proto), src).b, 2, 'plain again');
      Object.defineProperty(Object.prototype, 'a', { set(value) { hits += 10 * value; }, configurable: true });
      Object.assign({}, src);
      check(hits, 11, 'Object.prototype setter');
      delete Object.prototype.a;
