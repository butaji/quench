var actions = {};
actions.a = function () {
  return "first";
};
actions.b = function () {
  return "second";
};
function run(key) {
  return actions[key]();
}
console.log(run("a"), run("b"), run("a"));
