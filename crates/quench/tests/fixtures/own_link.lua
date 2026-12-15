-- A returning read and a loop read warm on one layout, then see a different slot.
local function link(node)
  return node.next
end

local function length(node)
  local count = 0
  while node do
    node = node.next
    count = count + 1
  end
  return count
end

local tail = { next = false }
local head = { next = tail }
for i = 1, 1000 do
  assert(link(head) == tail and length(head) == 2)
end
local other = { payload = head, next = tail }
print(link(other) == tail, length(other))
local parent = { next = head }
setmetatable(other, { __index = parent })
other.next = nil
print(link(other) == head, length(other))
other.next = false
print(link(other) == false, length(other))
print(pcall(link, nil) == false)
