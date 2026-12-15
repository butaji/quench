
                class Base { constructor() { this.base = 4; } }
                var chain = class extends Base { constructor() { super(); } };
                for (let i = 0; i < 4; i++) {
                    chain = class extends chain { constructor() { super(); } };
                }
                print(new chain().base);
                function factory() {
                    var classes = [], objects = [];
                    let enclosing = 0;
                    for (let i = 0; i < 2; i++) {
                        classes.push(class Named extends Base {
                            #value = i;
                            self() { return Named; }
                            value() { return this.#value + enclosing; }
                        });
                        objects.push({__proto__: {value: i}, read() { return super.value; }});
                        enclosing++;
                    }
                    return [classes, objects];
                }
                var result = factory(), classes = result[0], objects = result[1];
                $262.gc();
                print(new classes[0]().value()); print(new classes[1]().value());
                print(new classes[0]().self() === classes[0]);
                print(new classes[1]().self() === classes[1]);
                print(objects[0].read()); print(objects[1].read());
            
// expect: 4
// expect: 2
// expect: 3
// expect: true
// expect: true
// expect: 0
// expect: 1
