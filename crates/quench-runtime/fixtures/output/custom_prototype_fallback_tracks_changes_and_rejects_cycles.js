// forms: Unspecialized
var first = { value: 1 };
var second = { value: 2 };
var receiver = Object.create(first);
function readValue(value) { return value.value; }
print(readValue(receiver));
print(readValue(receiver));
Object.setPrototypeOf(receiver, second);
print(readValue(receiver));
try { Object.setPrototypeOf(receiver, receiver); print("cycle-accepted"); }
catch (error) { print("cycle-rejected"); }
print(Object.getPrototypeOf(receiver) === second);
// expect: 1
// expect: 1
// expect: 2
// expect: cycle-rejected
// expect: true
