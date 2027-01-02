function getRequire() { return require; }
const local = getRequire();
console.log(local === require, local('path').basename('/a/b'));
