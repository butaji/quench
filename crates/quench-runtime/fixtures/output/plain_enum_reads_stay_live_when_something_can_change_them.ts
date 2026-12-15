function written() {
    enum Color { Red, Green = 5 }
    for (let i = 0; i < 2; i++) (Color as any).Green = i + 7;
    return Color.Green;
}
function passed() {
    enum Color { Green = 5 }
    const show = (value: any) => value.Green;
    let total = 0;
    for (let i = 0; i < 2; i++) total += show(Color) + Color.Green;
    return total;
}
console.log([written(), passed()].join(" "));
// expect: 8 20
