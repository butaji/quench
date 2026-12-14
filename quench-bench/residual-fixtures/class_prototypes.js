class Left { read() { return 12; } }
class Right { read() { return 30; } }
console.log(Left.prototype.read() + Right.prototype.read());
