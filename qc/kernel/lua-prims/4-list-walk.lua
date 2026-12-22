-- => 100000
local head = nil
for i = 1, 100 do head = {v = i, next = head} end
local n = 0
for r = 1, arg[1] * 1000 do
  local p = head
  while p do
    n = n + 1
    p = p.next
  end
end
print(n)
