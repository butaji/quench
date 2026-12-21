// => moves 1023 0
function Disk(size) { this.size = size; this.next = null; }
function Towers(disks) { this.piles = [null, null, null]; this.moves = 0; for (var d = disks - 1; d >= 0; d--) { var k = new Disk(d); k.next = this.piles[0]; this.piles[0] = k; } }
Towers.prototype.moveTop = function (from, to) { var k = this.piles[from]; this.piles[from] = k.next; k.next = this.piles[to]; this.piles[to] = k; this.moves++; };
Towers.prototype.moveDisks = function (n, from, to) { if (n === 1) return this.moveTop(from, to); var via = 3 - from - to; this.moveDisks(n - 1, from, via); this.moveTop(from, to); this.moveDisks(n - 1, via, to); };
var t = new Towers(10); t.moveDisks(10, 0, 2); print("moves", t.moves, t.piles[2].size);
