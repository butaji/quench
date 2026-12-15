
            var receiverReads = 0;
            class Counter {
                #value = '4';
                #big = 3n;
                #method() {}
                static #static = 10;
                read() { return this.#value; }
                post(object = this) { return object.#value++; }
                pre() { return ++this.#value; }
                down() { return this.#value--; }
                big() { print(this.#big++ === 3n); print(--this.#big === 3n); }
                method() { return this.#method++; }
                static down() { return --this.#static; }
                static take(value) {
                    return (() => { receiverReads++; return value; })().#value++;
                }
            }
            var counter = new Counter();
            print(counter.post()); print(counter.read());
            print(counter.pre()); print(counter.down()); print(counter.read());
            counter.big();
            try { counter.method(); } catch (error) { print(error.name); }
            try { counter.post(new Proxy(counter, {})); } catch (error) { print(error.name); }
            Object.freeze(counter);
            print(counter.post()); print(counter.read());
            print(Counter.down());
            print(Counter.take(counter)); print(receiverReads); print(counter.read());
            var events = [], stored = 9n;
            class Accessor {
                get #value() {
                    events.push('get');
                    return {[Symbol.toPrimitive]() { events.push('convert'); $262.gc(); return stored; }};
                }
                set #value(value) { events.push('set'); $262.gc(); stored = value; }
                post() { return this.#value++; }
                pre() { return ++this.#value; }
            }
            var accessor = Object.freeze(new Accessor());
            print(accessor.post() === 9n); print(stored === 10n);
            print(accessor.pre() === 11n); print(stored === 11n);
            print(events.join(','));
// expect: 4
// expect: 5
// expect: 6
// expect: 6
// expect: 5
// expect: true
// expect: true
// expect: TypeError
// expect: TypeError
// expect: 5
// expect: 6
// expect: 9
// expect: 6
// expect: 1
// expect: 7
// expect: true
// expect: true
// expect: true
// expect: true
// expect: get,convert,set,get,convert,set
