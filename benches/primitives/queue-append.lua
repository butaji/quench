-- Richards: a packet goes to the end of a queue that is walked from its head. Four packets go around in two queues.
local Queue = {}
function Queue.append (packet, queue_head)
  packet.link = nil
  if queue_head == nil then return packet end
  local mouse = queue_head
  local link = mouse.link
  while link ~= nil do
    mouse = link
    link = mouse.link
  end
  mouse.link = packet
  return queue_head
end
-- AT RUN TIME
local a, b
for i = 1, 4 do a = Queue.append({link = nil, datum = i}, a) end
local sum = 0
for r = 1, tonumber(arg[1]) do
  for i = 1, 64 do
    local packet = a
    a = packet.link
    b = Queue.append(packet, b)
    sum = sum + packet.datum * i % 5
    if a == nil then a, b = b, nil end
  end
end
print(sum)
