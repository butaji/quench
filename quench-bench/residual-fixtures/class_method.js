class Box {
    constructor(x) { this.x = x; }
    read() { return this.x; }
}
console.log(new Box(42).read());
