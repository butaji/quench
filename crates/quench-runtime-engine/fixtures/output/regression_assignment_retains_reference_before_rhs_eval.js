
            function simple(declaration) {
              var x = 0;
              var inner = (function() { x = (eval(declaration), 1); return x; })();
              print(inner); print(x);
            }
            simple('var x;'); simple('var x = 2;');
            function compound() {
              var x = 4;
              var inner = (function() { x += (eval('var x = 9;'), 3); return x; })();
              print(inner); print(x);
            }
            compound();
            function logical() {
              var x = 0;
              var inner = (function() { x ||= (eval('var x = 9;'), 3); return x; })();
              print(inner); print(x);
            }
            logical();
            var referenceGlobal = 4;
            function globalReference() { referenceGlobal = (eval('var referenceGlobal = 9;'), 7); print(referenceGlobal); }
            globalReference(); print(referenceGlobal);
            function ownLocal() { var x = 1; x = (eval('var x = 2;'), 3); print(x); }
            ownLocal();
            function lexical() { let x = 4; function inner() { x = (eval('var x = 9;'), $262.gc(), 7); print(x); } inner(); print(x); }
            lexical();
            function immutable() { const x = 4; function inner() { try { x = (eval('var x = 9;'), 7); } catch(e) { print(e instanceof TypeError); } print(x); } inner(); print(x); }
            immutable();
            function mapped(x) { function inner() { x = (eval('var x = 9;'), $262.gc(), 7); print(x); } inner(); print(x); print(arguments[0]); }
            mapped(4);
            function block() { let x = 4; { let x = 5; x = (eval(''), 7); print(x); } print(x); }
            block();
            
// expect: undefined
// expect: 1
// expect: 2
// expect: 1
// expect: 9
// expect: 7
// expect: 9
// expect: 3
// expect: 9
// expect: 7
// expect: 3
// expect: 9
// expect: 7
// expect: true
// expect: 9
// expect: 4
// expect: 9
// expect: 7
// expect: 7
// expect: 7
// expect: 4
