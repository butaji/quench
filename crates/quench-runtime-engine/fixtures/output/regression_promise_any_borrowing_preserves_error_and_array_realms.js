
            var foreign = $262.createRealm().global;
            var localError = AggregateError.prototype, localArray = Array.prototype;
            var foreignError = foreign.AggregateError.prototype, foreignArray = foreign.Array.prototype;
            foreign.AggregateError = {prototype: {poison: true}};
            globalThis.AggregateError = {prototype: {poison: true}};
            function inspect(error, errorHome, arrayHome) {
                $262.gc();
                return [Error.isError(error), Object.getPrototypeOf(error) === errorHome,
                    Object.getPrototypeOf(error.errors) === arrayHome, error.errors.join(',')].join(':');
            }
            function foreignCheck(error) {return inspect(error, foreignError, foreignArray);}
            function localCheck(error) {return inspect(error, localError, localArray);}
            Promise.all([
                foreign.Promise.any.call(Promise, []).catch(foreignCheck),
                foreign.Promise.any.call(Promise, [Promise.reject(1), Promise.reject(2)]).catch(foreignCheck),
                Promise.any.call(foreign.Promise, []).catch(localCheck),
                Promise.any.call(foreign.Promise, [foreign.Promise.reject(3)]).catch(localCheck)
            ]).then(function(results) {for (var result of results) print(result);});
            
// expect: true:true:true:
// expect: true:true:true:1,2
// expect: true:true:true:
// expect: true:true:true:3
