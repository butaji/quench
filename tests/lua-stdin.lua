-- Standard input is read as far as each read needs it: a line, a number, a count, the rest. With the argument "input" this prints the text to give it.
if arg[1] == 'input' then
  io.write('first line\nsecond\n42 -1.5e3\nabcdef\n\n')
  for i = 1, 3 do io.write(('x'):rep(70000), '\n') end
  io.write(('y'):rep(199999), '\n')
  return
end
local function same(got, want) if got ~= want then error(string.format('got %q, not %q', tostring(got), tostring(want)), 2) end end
same(io.read(), 'first line')
same(io.read('L'), 'second\n')
same(io.read('n'), 42)
same(io.read('n'), -1.5e3)
same(io.read(1), '\n')
same(io.stdin:read(0), '')
same(io.stdin:read(3), 'abc')
same(io.read('*l'), 'def')
same(io.read(), '')
local n = 0
for l in io.lines() do n = n + 1 same(#l, 70000) if n == 3 then break end end
same(n, 3)
local rest = io.read('a')
same(#rest, 200000)
same(io.read('a'), '')
same(io.read(), nil)
same(io.read(0), nil)
same(io.read(5), nil)
print('lua stdin ok')
