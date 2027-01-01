console.log(0b1010, 0B1_01, 0o77, 0O7_0, 0xff_ff, 0XCA_FE);
console.log(1_234, 0.1_25, .5_0, 1_2.3_4e+0_2, 1e-0_1);
console.log(010, 08, 009.25, 0xffffffffffffffff, 0x10000000000000001);
function strictNumber() { "use strict"; return 0o10; }
function escaped() { "use\x20strict"; return 010; }
function continued() { "use strict"
  + 010; return 08; }
console.log(strictNumber(), escaped(), continued(), 010);
var e = 0;
e - 1;
e + (e = 2);
console.log(e);
