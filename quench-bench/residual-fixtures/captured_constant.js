let offset = 3;
class First {
    static read() { return offset; }
}
class Second {
    static read() { return 5; }
}
console.log(First.read() + Second.read());
