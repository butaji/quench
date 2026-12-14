"use strict";

function useDefault(value = 5) {
  return value;
}

function read(options) {
  const value = useDefault(options.setting);
  return { value };
}

function check(left, right, expected) {
  for (let i = 0; i < 20000; ++i) {
    const result = read(i % 2 ? left : right);
    if (result.value !== expected) throw new Error(String(result.value));
  }
  console.log(expected);
}

check({}, { other: true }, 5);
const root = { setting: 13 };
const parent = Object.create(root);
const left = Object.create(parent);
const right = Object.assign(Object.create(parent), { other: true });
check(left, right, 13);
parent.setting = 19;
check(left, right, 19);
delete parent.setting;
check(left, right, 13);
delete root.setting;
check(left, right, 5);
