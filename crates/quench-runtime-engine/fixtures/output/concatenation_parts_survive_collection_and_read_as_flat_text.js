// forms: Specialized
// A concatenation held as parts keeps its pieces alive through collections, and reads the
// same as the flat text as a key, in `===`, as a length, and as a part of another one.

      function make(tag) { return 'String for key ' + tag + ' in leaf node'; }
      function churn() { for (var k = 0; k < 40000; k++) { make(k + 0.25); } }
      var kept = [];
      for (var i = 0; i < 64; i++) { kept.push(make(i + 0.5)); }
      churn();
      var table = {};
      table[kept[3]] = 'found';
      churn();
      print(kept[0]); print(kept[63].length);
      print(table['String for key 3.5 in leaf node']);
      print(kept[7] === 'String for key 7.5 in leaf node');
      var chain = make(1);
      for (var j = 0; j < 4; j++) { chain = make(j) + chain; churn(); }
      print(chain.length);
    
// expect: String for key 0.5 in leaf node
// expect: 32
// expect: found
// expect: true
// expect: 145
