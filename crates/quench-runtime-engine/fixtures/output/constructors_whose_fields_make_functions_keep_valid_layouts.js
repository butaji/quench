
            class Direct { read = () => this.v; constructor(v) { this.v = v; } }
            class Apart { make = function () { return 1; }; constructor(v = 2, { w } = { w: 3 }) { this.v = v + w; } }
            print(new Direct(4).read()); print(new Apart().v + new Apart().make());
            
// expect: 4
// expect: 6
