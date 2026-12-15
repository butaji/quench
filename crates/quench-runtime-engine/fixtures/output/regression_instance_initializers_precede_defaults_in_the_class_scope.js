
            var scope = 'outer', body = 'outer-body', events = [];
            class Base {
                #private = (events.push('private'), 'hello');
                public = (events.push('public'), scope);
                evalRead = (events.push('eval'), eval('scope'));
                bodyRead = body;
                target = new.target;
                evalTarget = eval('new.target');
                read = () => [scope, this, eval('new.target')];
                function = function () {};
                #method() { return 'method'; }
                constructor(scope = (events.push('default'), this.#private),
                            method = (events.push('method-default'), this.#method())) {
                    var body = 'constructor-body';
                    events.push('body');
                    this.value = scope;
                    print(scope); print(method);
                }
            }
            var first = new Base();
            print(events.join(',')); events = [];
            print(first.public); print(first.evalRead); print(first.bodyRead);
            print(first.target === undefined); print(first.evalTarget === undefined);
            print(first.function.name);
            var read = first.read;
            $262.gc(); print(read()[0]); print(read()[1] === first);
            print(read()[2] === undefined);
            class Derived extends Base {
                own = (events.push('derived-field'), this.value);
                constructor(value = (events.push('derived-default'), 'provided')) {
                    events.push('before-super'); super(value);
                    events.push('after-super');
                }
            }
            var second = new Derived();
            print(second.own); print(second.public);
            print(events.join(','));
            var marker = {}, defaultCalls = 0;
            class Abrupt {
                value = (() => { throw marker; })();
                constructor(value = defaultCalls++) {}
            }
            try { new Abrupt(); } catch (error) { print(error === marker); }
            print(defaultCalls);
            class Early extends Base {
                constructor(value = this.public) { super(value); }
            }
            try { new Early(); } catch (error) { print(error.name); }
            
// expect: hello
// expect: method
// expect: private,public,eval,default,method-default,body
// expect: outer
// expect: outer
// expect: outer-body
// expect: true
// expect: true
// expect: function
// expect: outer
// expect: true
// expect: true
// expect: provided
// expect: method
// expect: provided
// expect: outer
// expect: derived-default,before-super,private,public,eval,method-default,body,derived-field,after-super
// expect: true
// expect: 0
// expect: ReferenceError
