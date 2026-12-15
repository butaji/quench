
            var home = AggregateError.prototype, arrayHome = Array.prototype;
            globalThis.AggregateError = {prototype: {poison: true}};
            var reason = {rank: 42};
            class Immediate extends Promise {
                static resolve(value) {return {then(resolve, reject) {reject(value);}};}
            }
            function inspect(error) {
                $262.gc();
                var d = Object.getOwnPropertyDescriptor(error, 'errors');
                return [Error.isError(error), Object.getPrototypeOf(error) === home,
                    Object.getPrototypeOf(error.errors) === arrayHome,
                    d.writable, d.enumerable, d.configurable,
                    error.errors.length, error.errors.length === 0 || error.errors[0] === reason].join(',');
            }
            Promise.all([
                Promise.any([]).catch(inspect),
                Promise.any([Promise.reject(reason)]).catch(inspect),
                Promise.any.call(Immediate, [reason]).catch(inspect)
            ]).then(function(results) {for (var result of results) print(result);});
            
// expect: true,true,true,true,false,true,0,true
// expect: true,true,true,true,false,true,1,true
// expect: true,true,true,true,false,true,1,true
