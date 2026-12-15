const enum Dir { Up = 1, Down = Up * 2, Name = "dir" }
const read = () => Dir.Down + Dir["Up"];
console.log(read() + Dir.Name + read.toString().includes("Dir"));
// expect: 3dirtrue
