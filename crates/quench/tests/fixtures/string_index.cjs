"use strict";

function weightedSum(digits) {
  let sum = 0;
  for (let i = 0; i < 16; ++i) {
    sum += parseInt(digits[i], 10) * (16 - i);
  }
  return sum;
}

let total = 0;
for (let j = 0; j < 10000; ++j) {
  total += weightedSum("3141592653589793");
}
console.log(total);
