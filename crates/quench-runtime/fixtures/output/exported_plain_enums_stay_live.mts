export enum Color { Green = 5 }
(Color as any).Green = 9;
console.log(Color.Green);
// expect: 9
