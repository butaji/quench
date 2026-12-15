
            var reference = 99;
            function owner() {
                function write() { 'use strict'; reference = 13; }
                function strictWrite() { 'use strict'; reference += 1; }
                function sloppyWrite() { with ({}) { reference = 15; } }
                eval('var reference = 1');
                write(); print(reference);
                strictWrite(); print(reference);
                sloppyWrite(); print(reference);
            }
            owner(); print(reference);
            
// expect: 13
// expect: 14
// expect: 15
// expect: 99
