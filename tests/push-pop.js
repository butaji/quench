
// push and pop: the usual array and all that are not
{
  const say = [], usual = [];
  for (let i = 0; i < 2000; i++) { say.push === [].push; if (i % 3 === 2) usual.pop(); else usual.push(i); }
  say.push(usual.length, usual[usual.length - 1]);
  const holes = new Array(3); holes.push(1); say.push(holes.length, 0 in holes, holes.pop(), holes.pop(), holes.length);
  const undef = []; for (let i = 0; i < 50; i++) undef.push(i % 2 ? undefined : i); say.push(undef.length, undef.pop(), undef.pop(), undef.length, 1 in undef);
  const long = [1, 2]; long.length = 5; long.push(9); say.push(long.length, long[5], long[3]);
  const copy = () => [1, 2, 3], one = copy(), two = copy(); one.push(4); one.pop(); one.pop(); say.push(one.join(), two.join());
  const named = [1]; named.name = 7; named.push(2); named[10] = 3; named.push(4); say.push(named.length, named.name, named.pop(), named.pop(), named.length);
  class Stack extends Array { top() { return this[this.length - 1]; } }
  const stack = new Stack(); stack.push(5); stack.push(6); stack.pop(); say.push(stack.top(), stack.length);
  const like = { length: 2, push: [].push, pop: [].pop }; like.push(8); say.push(like.length, like[2], like.pop(), like.length);
  const many = []; say.push(many.push(1, 2, 3), many.push(), many.pop(), many.pop(), many.pop(), many.pop(), many.length);
  const gone = [1, 2, 3]; delete gone[1]; gone.pop(); say.push(gone.length, gone.pop(), gone.length);
  const seen = new Proxy([], {}); seen.push(1); say.push(seen.length, seen.pop());
  console.log(say.join(" "));
}
