type Box<T> = { value: T };
interface Item { readonly value: number }
function identity<T>(value: T): T { return value; }
function add(value: number): number { return value + 1; }
const item: Item = { value: 7 };
(item as any).value = 'changed';
for (let i = 0; i < 256; i++) add(i);
console.log(item.value + 1);
console.log(add(('text' as unknown) as number));
console.log(identity<string>('typed'));
console.log((5 satisfies number) + 1);
// expect: changed1
// expect: text1
// expect: typed
// expect: 6
