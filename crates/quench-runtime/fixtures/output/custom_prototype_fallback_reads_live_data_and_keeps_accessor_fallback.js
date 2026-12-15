// forms: Unspecialized
var getterCalls = 0;
var prototype = { value: 1 };
var receiver = Object.create(prototype);
function readValue(value) { return value.value; }
print(readValue(receiver));
print(readValue(receiver));
prototype.value = 2;
print(readValue(receiver));
Object.defineProperty(prototype, "value", {
  get: function() { getterCalls += 1; return this === receiver ? getterCalls + 2 : -1; },
  configurable: true
});
print(readValue(receiver));
print(readValue(receiver));
print(getterCalls);
var nextPrototype = { value: 8 };
Object.setPrototypeOf(receiver, nextPrototype);
print(readValue(receiver));
receiver.value = 9;
print(readValue(receiver));
// expect: 1
// expect: 1
// expect: 2
// expect: 3
// expect: 4
// expect: 2
// expect: 8
// expect: 9
