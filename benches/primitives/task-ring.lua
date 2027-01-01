-- Richards: the scheduler goes through its tasks: may this one run? 64 tasks, three flags each, a third of them changes every round.
local Task = {}
function Task.new (link, i)
  return setmetatable({packet_pending = i % 3 == 0, task_waiting = i % 2 == 0, task_holding = i % 5 == 0, link = link, identity = i}, {__index = Task})
end
function Task:is_task_holding_or_waiting () return self.task_holding or (not self.packet_pending and self.task_waiting) end
local list
for i = 1, 64 do list = Task.new(list, i) end
local scheduler = {current_task = nil, runs = 0}
function scheduler:go ()
  self.current_task = list
  while self.current_task ~= nil do
    if self.current_task:is_task_holding_or_waiting() then
      self.current_task = self.current_task.link
    else
      local task = self.current_task
      self.runs = self.runs + task.identity
      task.task_waiting = not task.task_waiting
      self.current_task = task.link
    end
  end
end
for r = 1, tonumber(arg[1]) do scheduler:go() end
print(scheduler.runs)
