
            function caller() {
                var offset = 39;
                function value() { return offset + 3; }
                eval('var f = function named([a = value(), ...rest]) { return a; };');
                print(f([]));
                print(f.name);
                eval('var inferred = function() {};');
                print(inferred.name);
            }
            caller();
            
// expect: 42
// expect: named
// expect: inferred
