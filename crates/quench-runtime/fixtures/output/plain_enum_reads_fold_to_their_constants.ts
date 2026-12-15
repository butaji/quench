function run() { enum Color { Red, Green = 5, Name = "n" } let total = 0; for (let i = 0; i < 3; i++) total += Color.Green; return total + Color.Name; }
console.log(run());
// expect: 15n
