-- Richards: a task is taken from the ring, its packet off its queue, and its function called, one of four kept in a field. 60 tasks.
local Packet, Task = {}, {}
local work = {
  function(packet, data) data.count = data.count + 1 return packet end,
  function(packet, data) if packet then data.pending = packet data.count = data.count + packet.kind end return packet end,
  function(packet, data) data.control = data.control * 5 % 64 if data.control % 2 == 0 then return nil end return packet end,
  function(packet, data) data.count = data.count - 1 return nil end,
}
function Task:is_waiting_with_packet () return self.packet_pending and self.task_waiting and not self.task_holding end
function Task:run ()
  local message
  if self:is_waiting_with_packet() then
    message = self.input
    self.input = message.link
    if self.input == nil then self.packet_pending = false self.task_waiting = false self.task_holding = false end
  else
    message = nil
  end
  return self.fn(message, self.handle)
end
-- AT RUN TIME
local first
for i = 1, 60 do
  local packet = i % 3 ~= 0 and {link = nil, kind = i % 7} or nil
  first = setmetatable({link = first, input = packet, fn = work[i % 4 + 1], handle = {count = i, control = i * 2 + 1, pending = nil},
                        packet_pending = packet ~= nil, task_waiting = packet ~= nil, task_holding = false}, {__index = Task})
end
local n = 0
for r = 1, tonumber(arg[1]) do
  local task = first
  while task do
    local packet = task:run()
    if packet then
      n = n + packet.kind
      packet.link = nil
      task.input = packet task.packet_pending = true task.task_waiting = true
    end
    task = task.link
  end
end
print(n * 2 + first.handle.count)
