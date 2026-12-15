
                print(JSON.stringify([1e20, 2**63, 123456789012345680000]));
                print(JSON.stringify([1e-6, 1e-7, 1e21, 1e300, 1.5e-7, 0.1]));
                print(JSON.stringify([-0, 0, NaN, Infinity, -Infinity]));
                print(JSON.parse('1e400')); print(JSON.parse('-1e400'));
                print(Object.is(JSON.parse('-0'), -0));
                print(Object.is(JSON.parse('-1e-400'), -0));
                JSON.parse('1e400', function (key, value, context) { print(context.source); return value; });
                print(JSON.stringify({n: new Number(2**63)}));
                print(JSON.stringify([0], function (key, value) { return key === '0' ? 1e20 : value; }));
                print(JSON.stringify(JSON.rawJSON('1e400')));
                JSON.parse('{"first":0,"target":-0}', function (key, value, context) {
                    if (key === 'first') this.target = 0;
                    if (key === 'target') print(context.source);
                    return value;
                });
            
// expect: [100000000000000000000,9223372036854776000,123456789012345680000]
// expect: [0.000001,1e-7,1e+21,1e+300,1.5e-7,0.1]
// expect: [0,0,null,null,null]
// expect: Infinity
// expect: -Infinity
// expect: true
// expect: true
// expect: 1e400
// expect: {"n":9223372036854776000}
// expect: [100000000000000000000]
// expect: 1e400
// expect: undefined
