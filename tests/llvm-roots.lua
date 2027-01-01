-- A queue retains only its last 17 nodes. An enclosing loop's original
-- input is dead once head advances, even across a collecting call.
local n = assert(tonumber(arg[1]))
local head = {value=0}
local tail = head
local weak = setmetatable({head}, {__mode="v"})
local i = 0
repeat
  i = i + 1
  tail.next = {value=i}
  tail = tail.next
  if i > 16 then head = head.next end
  if i == n-1 then
    collectgarbage()
    collectgarbage()
    assert(not weak[1], "old queue head is retained")
  end
until i >= n
assert(head.value == n-16 and tail.value == n)

-- The opposite case. Only the next iteration reads the new state.
local current = {count=0}
for j=1,n do
  local v = current.count
  assert(v == j-1)
  current = {count=v+1}
  if j % 7 == 0 then collectgarbage() end
end

-- A nested loop may exit early or leave via an error handler. Neither path
-- should lose the enclosing loop's live table when the collector moves it.
local function advance(state, j)
  for k=1,3 do
    if j % 5 == 0 and k == 2 then break end
    collectgarbage()
    state.total = state.total + 1
    if j % 7 == 0 then error(state, 0) end
  end
  return state
end
local state = {total=0}
local expected = 0
for j=1,43 do
  local ok, result = pcall(advance, state, j)
  assert(ok == (j % 7 ~= 0) and result == state)
  expected = expected + ((j % 7 == 0 or j % 5 == 0) and 1 or 3)
  assert(state.total == expected)
end
