
                var events = [];
                function Base(value) { events.push('base'); this.value = value; this.target = new.target; }
                class Direct extends Base {
                    constructor() { super((events.push('argument'), Object.setPrototypeOf(Direct, null), 7)); }
                }
                try { print(new Direct().value); } catch (error) { print(error.name); }
                print(events.join(','));
                events = [];
                class Spread extends Base {
                    constructor() {
                        super(...{ [Symbol.iterator]() {
                            events.push('iterator'); Object.setPrototypeOf(Spread, null);
                            var done = false;
                            return { next() {
                                events.push('next');
                                if (done) return {done: true};
                                done = true; return {value: 9, done: false};
                            }};
                        }});
                    }
                }
                try { print(new Spread().value); } catch (error) { print(error.name); }
                print(events.join(','));
                var marker = {}, argumentCalls = 0;
                class Invalid extends Base {
                    constructor() { super((argumentCalls++, (() => { throw marker; })())); }
                }
                Object.setPrototypeOf(Invalid, Math.sin);
                try { new Invalid(); } catch (error) { print(error === marker); }
                print(argumentCalls);
                class InvalidSpread extends Base {
                    constructor() { super(...{[Symbol.iterator]() { throw marker; }}); }
                }
                Object.setPrototypeOf(InvalidSpread, null);
                try { new InvalidSpread(); } catch (error) { print(error === marker); }
                class Checked extends Base {
                    constructor() { super((argumentCalls++, 1)); }
                }
                Object.setPrototypeOf(Checked, Math.sin);
                try { new Checked(); } catch (error) { print(error.name); }
                print(argumentCalls);
                var retained = Base;
                class Replaced extends Base {
                    constructor() { super((Base = function () { throw marker; }, 11)); }
                }
                print(new Replaced().value);
                Base = retained;
                class Implicit extends Base {}
                print(new Implicit(13).value);
                var prototypeReads = 0;
                var target = new Proxy(function Target() {}, {
                    get(target, key, receiver) {
                        if (key === 'prototype') { prototypeReads++; $262.gc(); }
                        return Reflect.get(target, key, receiver);
                    }
                });
                var constructed = Reflect.construct(Implicit, [17], target);
                print(constructed.value); print(prototypeReads); print(constructed.target === target);
                
// expect: 7
// expect: argument,base
// expect: 9
// expect: iterator,next,next,base
// expect: true
// expect: 1
// expect: true
// expect: TypeError
// expect: 2
// expect: 11
// expect: 13
// expect: 17
// expect: 1
// expect: true
