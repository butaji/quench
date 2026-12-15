// forms: Specialized
// A strict body that reads `arguments` as an object on one branch and forwards it on the other
// (`KeptArguments::Passes`), applied from a lane past its entry threshold: the native forwarding
// call leaves the lane with the marker in a register, and the frame it materializes forwards the
// values passed (moment's `createUTCDate`). Expected values are Node's (v22).

      'use strict';
      function u(y) { var d; if (y < 0) { Array.prototype.slice.call(arguments); } else { d = new Date(Date.UTC.apply(null, arguments)); } return d; }
      function parts() { try { return [2019, 0, 1]; } finally {} }
      function fromArray(c) { var i, input = [], cur = parts(); for (i = 0; i < 3 && c._a[i] == null; ++i) { c._a[i] = input[i] = cur[i]; } c._d = (c.u ? u : null).apply(null, input); }
      function mk() { var c = { u: true, _a: [] }; fromArray(c); return c._d.getTime(); }
      var bad = -1;
      for (var i = 0; i < 20; i++) { var t = mk(); if (t !== 1546300800000 && bad < 0) bad = i; }
      print(bad);
    
// expect: -1
