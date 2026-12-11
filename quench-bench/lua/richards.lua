-- Martin Richards OS kernel simulation benchmark (OO tables + metatables)
local ID_IDLE = 1
local ID_WORKER = 2
local ID_HANDLER_A = 3
local ID_HANDLER_B = 4
local ID_DEVICE_A = 5
local ID_DEVICE_B = 6
local NUMBER_OF_IDS = 6

local KIND_DEVICE = 0
local KIND_WORK = 1
local DATA_SIZE = 4
local COUNT = 1000
local EXPECTED_QUEUE_COUNT = 2322
local EXPECTED_HOLD_COUNT = 928

local function new_packet(link, id, kind)
  return {
    link = link,
    id = id,
    kind = kind,
    a1 = 1,
    a2 = { 0, 0, 0, 0 },
  }
end

local function packet_add_to(pkt, queue)
  pkt.link = nil
  if not queue then
    return pkt
  end
  local next_p = queue
  while next_p.link do
    next_p = next_p.link
  end
  next_p.link = pkt
  return queue
end

local STATE_RUNNING = 0
local STATE_RUNNABLE = 1
local STATE_SUSPENDED = 2
local STATE_HELD = 4
local STATE_SUSPENDED_RUNNABLE = 3

local TaskControlBlock = {}
TaskControlBlock.__index = TaskControlBlock

local function new_tcb(link, id, priority, queue, task)
  local state = queue and STATE_SUSPENDED_RUNNABLE or STATE_SUSPENDED
  return setmetatable({
    link = link,
    id = id,
    priority = priority,
    queue = queue,
    task = task,
    state = state,
  }, TaskControlBlock)
end

function TaskControlBlock:set_running()
  self.state = STATE_RUNNING
end

function TaskControlBlock:is_held_or_suspended()
  return self.state >= STATE_HELD or self.state == STATE_SUSPENDED
end

function TaskControlBlock:mark_as_held()
  if self.state < STATE_HELD then
    self.state = self.state + STATE_HELD
  end
end

function TaskControlBlock:mark_as_not_held()
  if self.state >= STATE_HELD then
    self.state = self.state - STATE_HELD
  end
end

function TaskControlBlock:mark_as_suspended()
  if (math.floor(self.state / 2) % 2) == 0 then
    self.state = self.state + STATE_SUSPENDED
  end
end

function TaskControlBlock:mark_as_runnable()
  if (self.state % 2) == 0 then
    self.state = self.state + STATE_RUNNABLE
  end
end

function TaskControlBlock:check_priority_add(task, packet)
  if not self.queue then
    self.queue = packet
    self:mark_as_runnable()
    if self.priority > task.priority then
      return self
    end
  else
    self.queue = packet_add_to(packet, self.queue)
  end
  return task
end

function TaskControlBlock:run()
  local packet = nil
  if self.state == STATE_SUSPENDED_RUNNABLE then
    packet = self.queue
    self.queue = packet.link
    if not self.queue then
      self.state = STATE_RUNNING
    else
      self.state = STATE_RUNNABLE
    end
  end
  return self.task:run(packet)
end

local Scheduler = {}
Scheduler.__index = Scheduler

local function new_scheduler()
  return setmetatable({
    queueCount = 0,
    holdCount = 0,
    blocks = {},
    list = nil,
    currentTcb = nil,
    currentId = nil,
  }, Scheduler)
end

function Scheduler:add_task(id, priority, queue, task)
  self.currentTcb = new_tcb(self.list, id, priority, queue, task)
  self.list = self.currentTcb
  self.blocks[id] = self.currentTcb
end

function Scheduler:release(id)
  local tcb = self.blocks[id]
  if not tcb then return nil end
  tcb:mark_as_not_held()
  if tcb.priority > self.currentTcb.priority then
    return tcb
  else
    return self.currentTcb
  end
end

function Scheduler:hold_current()
  self.holdCount = self.holdCount + 1
  self.currentTcb:mark_as_held()
  return self.currentTcb.link
end

function Scheduler:suspend_current()
  self.currentTcb:mark_as_suspended()
  return self.currentTcb
end

function Scheduler:queue(packet)
  local t = self.blocks[packet.id]
  if not t then return t end
  self.queueCount = self.queueCount + 1
  packet.link = nil
  packet.id = self.currentId
  return t:check_priority_add(self.currentTcb, packet)
end

function Scheduler:schedule()
  self.currentTcb = self.list
  while self.currentTcb do
    if self.currentTcb:is_held_or_suspended() then
      self.currentTcb = self.currentTcb.link
    else
      self.currentId = self.currentTcb.id
      self.currentTcb = self.currentTcb:run()
    end
  end
end

local IdleTask = {}
IdleTask.__index = IdleTask

-- Exact 16-bit XOR helper (portable across Lua 5.1/5.5/Luau/LuaJIT)
local function bxor16(a, b)
  local r = 0
  local bit = 1
  while a > 0 or b > 0 do
    local aa = a % 2
    local bb = b % 2
    if aa ~= bb then
      r = r + bit
    end
    a = math.floor(a / 2)
    b = math.floor(b / 2)
    bit = bit * 2
  end
  return r
end

function IdleTask:run(_)
  self.count = self.count - 1
  if self.count == 0 then
    return self.scheduler:hold_current()
  end
  if (self.v1 % 2) == 0 then
    self.v1 = math.floor(self.v1 / 2)
    return self.scheduler:release(ID_DEVICE_A)
  else
    self.v1 = bxor16(math.floor(self.v1 / 2), 0xD008)
    return self.scheduler:release(ID_DEVICE_B)
  end
end

local WorkerTask = {}
WorkerTask.__index = WorkerTask
function WorkerTask:run(packet)
  if not packet then
    return self.scheduler:suspend_current()
  end
  if self.v1 == ID_HANDLER_A then
    self.v1 = ID_HANDLER_B
  else
    self.v1 = ID_HANDLER_A
  end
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
  if packet then
    if packet.kind == KIND_WORK then
      self.v1 = packet_add_to(packet, self.v1)
    else
      self.v2 = packet_add_to(packet, self.v2)
    end
  end
  if self.v1 then
    local work = self.v1
    local count = work.a1
    if count > DATA_SIZE then
      self.v1 = work.link
      return self.scheduler:queue(work)
    end
    if self.v2 then
      local v = self.v2
      self.v2 = v.link
      v.a1 = work.a2[count]
      work.a1 = count + 1
      return self.scheduler:queue(v)
    end
  end
  return self.scheduler:suspend_current()
end

local DeviceTask = {}
DeviceTask.__index = DeviceTask
function DeviceTask:run(packet)
  if not packet then
    if not self.v1 then
      return self.scheduler:suspend_current()
    end
    local v = self.v1
    self.v1 = nil
    return self.scheduler:queue(v)
  else
    self.v1 = packet
    return self.scheduler:hold_current()
  end
end

local function run_richards()
  local scheduler = new_scheduler()
  local tcb = new_tcb(scheduler.list, ID_IDLE, 0, nil, setmetatable({ scheduler = scheduler, v1 = 1, count = COUNT }, IdleTask))
  tcb:set_running()
  scheduler.list = tcb
  scheduler.blocks[ID_IDLE] = tcb

  local queue = new_packet(nil, ID_WORKER, KIND_WORK)
  queue = new_packet(queue, ID_WORKER, KIND_WORK)
  scheduler:add_task(ID_WORKER, 1000, queue, setmetatable({ scheduler = scheduler, v1 = ID_HANDLER_A, v2 = 0 }, WorkerTask))

  queue = new_packet(nil, ID_DEVICE_A, KIND_DEVICE)
  queue = new_packet(queue, ID_DEVICE_A, KIND_DEVICE)
  queue = new_packet(queue, ID_DEVICE_A, KIND_DEVICE)
  scheduler:add_task(ID_HANDLER_A, 2000, queue, setmetatable({ scheduler = scheduler, v1 = nil, v2 = nil }, HandlerTask))

  queue = new_packet(nil, ID_DEVICE_B, KIND_DEVICE)
  queue = new_packet(queue, ID_DEVICE_B, KIND_DEVICE)
  queue = new_packet(queue, ID_DEVICE_B, KIND_DEVICE)
  scheduler:add_task(ID_HANDLER_B, 3000, queue, setmetatable({ scheduler = scheduler, v1 = nil, v2 = nil }, HandlerTask))

  scheduler:add_task(ID_DEVICE_A, 4000, nil, setmetatable({ scheduler = scheduler, v1 = nil }, DeviceTask))
  scheduler:add_task(ID_DEVICE_B, 5000, nil, setmetatable({ scheduler = scheduler, v1 = nil }, DeviceTask))

  scheduler:schedule()
  if scheduler.queueCount ~= EXPECTED_QUEUE_COUNT or scheduler.holdCount ~= EXPECTED_HOLD_COUNT then
    error("bad richards result: " .. scheduler.queueCount .. " / " .. scheduler.holdCount)
  end
  return scheduler.queueCount, scheduler.holdCount
end

local q, h = 0, 0
for i = 1, 15 do
  q, h = run_richards()
end
print(q .. " " .. h)
