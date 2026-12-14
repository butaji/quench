class Counter {
    constructor(value) { this.value = value; }
    static read(value) { return value + 1; }
    read() { return this.value; }
}
console.log(Counter.read(10), new Counter(20).read());
