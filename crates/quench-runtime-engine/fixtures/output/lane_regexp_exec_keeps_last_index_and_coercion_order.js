// forms: Specialized
// Exec calls made from frameless activations: a global pattern advances `lastIndex`,
// an object `lastIndex` is still converted exactly once per call, and a frozen global
// pattern still throws when exec writes `lastIndex`.

      function step(re, text) { return re.exec(text); }
      function match(layer, text) { return step(layer.re, text); }
      const global = { re: /a/g };
      const seen = [];
      for (let i = 0; i < 3; i++) {
        const found = match(global, 'aab');
        seen.push(found ? found.index : 'null', global.re.lastIndex);
      }
      let conversions = 0;
      const plain = { re: /b/ };
      plain.re.lastIndex = { valueOf() { conversions++; return 0; } };
      for (let i = 0; i < 2; i++) seen.push(match(plain, 'ab').index);
      seen.push(conversions);
      const frozen = { re: Object.freeze(/a/g) };
      try { match(frozen, 'a'); seen.push('no throw'); } catch (error) { seen.push(error.constructor.name); }
      print(seen.join(','));
    
// expect: 0,1,1,2,null,0,1,1,2,TypeError
