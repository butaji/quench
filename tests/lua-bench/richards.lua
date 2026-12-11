-- Richards scheduler benchmark (OO method/metatable dispatch, compatible with Lua 5.4 & LuaJIT 2.1)
local ID_IDLE = 1
local ID_WORKER = 2
local ID_HANDLER_A = 3
local ID_HANDLER_B = 4
local ID_DEVICE_A = 5
local ID_DEVICE_B = 6
local COUNT = 1000

local DATA_SIZE = 4
local KIND_DEVICE = 0
local KIND_WORK = 1

local function Scheduler()
  return { queue_count = 0, hold_count = 0, blocks = {}, list = nil, current_tcb = nil, current_id = nil }
end

local TaskControlBlock = {}
TaskControlBlock.__index = TaskControlBlock

local function new_tcb(link, id, priority, queue, task)
  local pending = queue ~= nil
  return setmetatable({
    link = link, id = id, priority = priority, queue = queue, task = task,
    packet_pending = pending, task_waiting = pending, task_holding = false
  }, TaskControlBlock)
end

function TaskControlBlock:set_running()
  self.task_holding = false
  self.task_waiting = false
  self.packet_pending = false
end

function TaskControlBlock:mark_as_not_held()
  self.task_holding = false
end

function TaskControlBlock:mark_as_held()
  self.task_holding = true
end

function TaskControlBlock:is_held_or_suspended()
  return self.task_holding or (not self.packet_pending and self.task_waiting)
end

function TaskControlBlock:mark_as_suspended()
  self.task_waiting = true
end

function TaskControlBlock:mark_as_runnable()
  self.packet_pending = true
end

function TaskControlBlock:run()
  local packet
  if self.task_waiting and self.packet_pending and not self.task_holding then
    packet = self.queue
    self.queue = packet.link
    if self.queue == nil then
      self:set_running()
    else
      self.task_waiting = false
      self.packet_pending = true
    end
  end
  return self.task:run(packet)
end

function TaskControlBlock:check_priority_add(task, packet)
  if self.queue == nil then
    self.queue = packet
    self:mark_as_runnable()
    if self.priority > task.priority then return self end
  else
    packet.link = nil
    local peek = self.queue
    local next_p = peek.link
    while next_p ~= nil do
      peek = next_p
      next_p = peek.link
    end
    peek.link = packet
  end
  return task
end

local SchedulerProto = {}
SchedulerProto.__index = SchedulerProto

function SchedulerProto:add_task(id, priority, queue, task)
  self.current_tcb = new_tcb(self.list, id, priority, queue, task)
  self.list = self.current_tcb
  self.blocks[id] = self.current_tcb
end

function SchedulerProto:release(id)
  local tcb = self.blocks[id]
  if tcb == nil then return tcb end
  tcb:mark_as_not_held()
  if tcb.priority > self.current_tcb.priority then
    return tcb
  end
  return self.current_tcb
end

function SchedulerProto:hold_current()
  self.hold_count = self.hold_count + 1
  self.current_tcb:mark_as_held()
  return self.current_tcb.link
end

function SchedulerProto:suspend_current()
  self.current_tcb:mark_as_suspended()
  return self.current_tcb
end

function SchedulerProto:queue(packet)
  local t = self.blocks[packet.id]
  if t == nil then return t end
  self.queue_count = self.queue_count + 1
  packet.link = nil
  packet.id = self.current_id
  return t:check_priority_add(self.current_tcb, packet)
end

function SchedulerProto:schedule()
  self.current_tcb = self.list
  while self.current_tcb ~= nil do
    if self.current_tcb:is_held_or_suspended() then
      self.current_tcb = self.current_tcb.link
    else
      self.current_id = self.current_tcb.id
      self.current_tcb = self.current_tcb:run()
    end
  end
end

local function Packet(link, id, kind)
  return { link = link, id = id, kind = kind, a1 = 1, a2 = { 0, 0, 0, 0 } }
end

local IdleTask = {}
IdleTask.__index = IdleTask
function IdleTask:run(packet)
  self.count = self.count - 1
  if self.count == 0 then return self.scheduler:hold_current() end
  local lsb = self.v1 % 2
  local shifted = (self.v1 - lsb) / 2
  if lsb == 0 then
    self.v1 = shifted
    return self.scheduler:release(ID_DEVICE_A)
  else
    self.v1 = (shifted + 53256) % 65536
    return self.scheduler:release(ID_DEVICE_B)
  end
end

local WorkerTask = {}
WorkerTask.__index = WorkerTask
function WorkerTask:run(packet)
  if packet == nil then return self.scheduler:suspend_current() end
  if self.v1 == ID_HANDLER_A then self.v1 = ID_HANDLER_B else self.v1 = ID_HANDLER_A end
  packet.id = self.v1
  packet.a1 = 1
  for i = 1, DATA_SIZE do
    self.v2 = self.v2 + 1
    if self.v2 > 26 then self.v2 = 1 end
    packet.a2[i] = self.v2
  end
  return self.scheduler:queue(packet)
end

local HandlerTask = {}
HandlerTask.__index = HandlerTask
function HandlerTask:run(packet)
  if packet ~= nil then
    if packet.kind == KIND_WORK then
      packet.link = nil
      if self.v1 == nil then self.v1 = packet else
        local p = self.v1; while p.link ~= nil do p = p.link end; p.link = packet
      end
    else
      packet.link = nil
      if self.v2 == nil then self.v2 = packet else
        local p = self.v2; while p.link ~= nil do p = p.link end; p.link = packet
      end
    end
  end
  if self.v1 ~= nil then
    local work = self.v1
    local count = work.a1
    if count > DATA_SIZE then
      self.v1 = work.link
      return self.scheduler:queue(work)
    end
    if self.v2 ~= nil then
      local dev = self.v2
      self.v2 = dev.link
      dev.a1 = work.a2[count]
      work.a1 = count + 1
      return self.scheduler:queue(dev)
    end
  end
  return self.scheduler:suspend_current()
end

local DeviceTask = {}
DeviceTask.__index = DeviceTask
function DeviceTask:run(packet)
  if packet == nil then
    if self.v1 == nil then return self.scheduler:suspend_current() end
    local v = self.v1
    self.v1 = nil
    return self.scheduler:queue(v)
  else
    self.v1 = packet
    return self.scheduler:hold_current()
  end
end

local function run_richards(iterations)
  local q_sum, h_sum = 0, 0
  for _ = 1, iterations do
    local s = setmetatable(Scheduler(), SchedulerProto)
    s:add_task(ID_IDLE, 0, nil, setmetatable({ scheduler = s, v1 = 1, count = COUNT }, IdleTask))
    local queue = Packet(nil, ID_WORKER, KIND_WORK)
    queue = Packet(queue, ID_WORKER, KIND_WORK)
    s:add_task(ID_WORKER, 1000, queue, setmetatable({ scheduler = s, v1 = ID_HANDLER_A, v2 = 0 }, WorkerTask))
    queue = Packet(nil, ID_DEVICE_A, KIND_DEVICE)
    queue = Packet(queue, ID_DEVICE_A, KIND_DEVICE)
    queue = Packet(queue, ID_DEVICE_A, KIND_DEVICE)
    s:add_task(ID_HANDLER_A, 2000, queue, setmetatable({ scheduler = s, v1 = nil, v2 = nil }, HandlerTask))
    queue = Packet(nil, ID_DEVICE_B, KIND_DEVICE)
    queue = Packet(queue, ID_DEVICE_B, KIND_DEVICE)
    queue = Packet(queue, ID_DEVICE_B, KIND_DEVICE)
    s:add_task(ID_HANDLER_B, 3000, queue, setmetatable({ scheduler = s, v1 = nil, v2 = nil }, HandlerTask))
    s:add_task(ID_DEVICE_A, 4000, nil, setmetatable({ scheduler = s, v1 = nil }, DeviceTask))
    s:add_task(ID_DEVICE_B, 5000, nil, setmetatable({ scheduler = s, v1 = nil }, DeviceTask))
    s:schedule()
    q_sum = q_sum + s.queue_count
    h_sum = h_sum + s.hold_count
  end
  return q_sum, h_sum
end

local iters = tonumber(arg and arg[1]) or 20
local q, h = run_richards(iters)
io.write(string.format("%d %d\n", q, h))
