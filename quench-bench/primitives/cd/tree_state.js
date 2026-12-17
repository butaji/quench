const treePrototype = {};
function make() {
    return Object.setPrototypeOf({root: undefined}, treePrototype);
}
function run(n) {
    const detector = {state: make()};
    detector.state.value = n;
    return detector.state.value;
}
console.log(run(process.argv[2] ? 26 : 24));
