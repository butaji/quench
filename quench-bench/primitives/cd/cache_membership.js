const cache = {cd: 1};
const hit = "cd" in cache ? 24 : 0;
const miss = "absent" in cache ? 0 : 26;
console.log(process.argv[2] ? miss : hit);
