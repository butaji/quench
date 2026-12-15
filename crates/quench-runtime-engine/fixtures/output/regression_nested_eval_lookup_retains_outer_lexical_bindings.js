
                var reads = [];
                for (let i = 0; i < 2; i++) {
                    const fixed = i + 7;
                    function middle() {
                        eval('0');
                        return () => {
                            eval('0');
                            print(i); print(fixed);
                            try { fixed = 10; } catch (error) { print(error.name); }
                            i += 2; print(i);
                        };
                    }
                    reads.push(middle());
                }
                $262.gc(); reads[0](); reads[1]();
            
// expect: 0
// expect: 7
// expect: TypeError
// expect: 2
// expect: 1
// expect: 8
// expect: TypeError
// expect: 3
