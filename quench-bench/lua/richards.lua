-- Simplified Richards-style OS scheduler written in OOP style.
-- Tasks are objects whose class is the metatable, with Class.__index = Class.

local Task = {}
Task.__index = Task

local IdleTask = setmetatable({}, { __index = Task })
IdleTask.__index = IdleTask

local WorkerTask = setmetatable({}, { __index = Task })
WorkerTask.__index = WorkerTask

local HandlerTask = setmetatable({}, { __index = Task })
HandlerTask.__index = HandlerTask

local DeviceTask = setmetatable({}, { __index = Task })
DeviceTask.__index = DeviceTask

local function new_task(class, id, priority)
  return setmetatable({
    id = id,
    priority = priority,
    queue = {},
    head = 1,
    tail = 0,
    processed = 0,
  }, class)
end

function Task:receive(pkt)
  self.tail = self.tail + 1
  self.queue[self.tail] = pkt
end

function Task:has_work()
  return self.head <= self.tail
end

function Task:take()
  local pkt = self.queue[self.head]
  self.queue[self.head] = nil
  self.head = self.head + 1
  return pkt
end

-- One scheduling step: handle one queued packet, or let a source produce.
function Task:step(sched)
  if self:has_work() then
    local pkt = self:take()
    self.processed = self.processed + 1
    self:handle(pkt, sched)
    return true
  end
  return self:source(sched)
end

function Task:source(sched)
  return false
end

function Task:handle(pkt, sched)
end

-- Idle task: produces work packets for worker task 2.
function IdleTask:source(sched)
  if self.remaining > 0 then
    self.remaining = self.remaining - 1
    sched:send(2, { kind = 1, datum = sched:random(1000) })
    return true
  end
  return false
end

-- Worker task: transforms the datum and alternates between handlers 4 and 5.
function WorkerTask:handle(pkt, sched)
  self.acc = (self.acc + pkt.datum) % 1000003
  local target = 4
  if self.toggle then
    target = 5
  end
  self.toggle = not self.toggle
  sched:send(target, { kind = 1, datum = (pkt.datum * 5 + self.id) % 977 })
end

-- Handler task: accumulates work and sends device requests for some packets.
function HandlerTask:handle(pkt, sched)
  self.total = (self.total + pkt.datum) % 1000003
  if pkt.datum % 3 == 0 then
    local dev = 7
    if pkt.datum % 2 == 0 then
      dev = 6
    end
    sched:send(dev, { kind = 2, datum = pkt.datum })
  end
end

-- Device task: records every request it receives.
function DeviceTask:handle(pkt, sched)
  self.total = (self.total + pkt.datum * (self.id + 1)) % 1000003
  self.requests = self.requests + 1
end

local Scheduler = {}
Scheduler.__index = Scheduler

function Scheduler.new()
  return setmetatable({ tasks = {}, order = {}, ticks = 0, seed = 7 }, Scheduler)
end

function Scheduler:add(task)
  self.tasks[task.id] = task
  self.order[#self.order + 1] = task
end

function Scheduler:send(id, pkt)
  self.tasks[id]:receive(pkt)
end

function Scheduler:random(n)
  self.seed = (self.seed * 16807) % 2147483647
  return self.seed % n + 1
end

function Scheduler:run()
  while true do
    local busy = false
    for _, task in ipairs(self.order) do
      if task:step(self) then
        busy = true
      end
    end
    self.ticks = self.ticks + 1
    if not busy then
      break
    end
  end
end

local ROUNDS = 250000
local sched = Scheduler.new()

local idle = new_task(IdleTask, 1, 10)
idle.remaining = ROUNDS
sched:add(idle)

local worker = new_task(WorkerTask, 2, 8)
worker.acc = 0
worker.toggle = false
sched:add(worker)

local h4 = new_task(HandlerTask, 4, 6)
h4.total = 0
sched:add(h4)

local h5 = new_task(HandlerTask, 5, 6)
h5.total = 0
sched:add(h5)

local d6 = new_task(DeviceTask, 6, 4)
d6.total = 0
d6.requests = 0
sched:add(d6)

local d7 = new_task(DeviceTask, 7, 4)
d7.total = 0
d7.requests = 0
sched:add(d7)

sched:run()

print("ticks: " .. sched.ticks)
print("worker processed: " .. worker.processed .. ", acc: " .. worker.acc)
print("handler 4 processed: " .. h4.processed .. ", total: " .. h4.total)
print("handler 5 processed: " .. h5.processed .. ", total: " .. h5.total)
print("device 6 requests: " .. d6.requests .. ", total: " .. d6.total)
print("device 7 requests: " .. d7.requests .. ", total: " .. d7.total)
