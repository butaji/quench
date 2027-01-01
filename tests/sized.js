function Packet(link, id) { this.link = link; this.id = id; this.a1 = 0; this.a2 = new Array(4); }
Packet.prototype.fill = function (n) { for (var i = 0; i < 4; i++) { this.a2[i] = n + i; } return this.a2[0] + this.a2[3]; };
function Queue() { this.blocks = new Array(6); this.list = null; }
Queue.prototype.add = function (id) { this.list = new Packet(this.list, id); this.blocks[id] = this.list; };
function round(k) {
  var q = new Queue(), sum = 0;
  for (var i = 0; i < 6; i++) q.add(i);
  for (var j = 0; j < 200; j++) sum += q.blocks[j % 6].fill(j + k);
  for (var p = q.list; p != null; p = p.link) sum += p.a2[1] + p.id;
  return sum;
}
var total = 0;
for (var r = 0; r < 300; r++) total += round(r);
console.log(total);
