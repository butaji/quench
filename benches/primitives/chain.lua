local rounds = tonumber(arg[1])
local heads = {}
for i = 1, 32 do
  heads[1] = {value = i, next = heads[1]}
end

-- One transfer pops a live node and pushes it onto a different stack.
local sum = 0
for i = 1, rounds do
  local from = sum % 3 + 1
  while not heads[from] do from = from % 3 + 1 end
  local node = heads[from]
  heads[from] = node.next
  local to = (from + node.value % 2) % 3 + 1
  node.next = heads[to]
  heads[to] = node
  node.value = (node.value + 1) % 256
  sum = (sum * 33 + node.value) % 1073741824
end
print(sum)
