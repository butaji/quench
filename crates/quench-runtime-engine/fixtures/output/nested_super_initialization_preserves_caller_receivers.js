
      (() => {
        class Base {}
        class Derived extends Base {}
        const make = () => new Derived();
        class Caller {
          constructor() { this.value = 42; }
          read(reason = make()) { return this.value; }
        }
        print(new Caller().read());
        class Captured extends Base {
          constructor() {
            const read = () => this;
            super();
            print(read() === this);
          }
        }
        new Captured();
      })();
    
// expect: 42
// expect: true
