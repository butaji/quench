-- Havlak: a walk in depth first order over a graph of 1,000 nodes, numbering them. Recursive, out edges in short lists. One step: one node numbered.
local UNVISITED = 2147483647
local N = 1000

local Node = {}
Node.__index = Node

function Node.new (name)
  return setmetatable({name = name, out_edges = {n = 0}, number = 0, last = 0}, Node)
end

function Node:add_out_edge (to)
  local out = self.out_edges
  out.n = out.n + 1
  out[out.n] = to
end

local Walk = {}
Walk.__index = Walk

function Walk:do_dfs (current_node, current)
  current_node.number = current
  local last_id = current
  local out = current_node.out_edges
  for i = 1, out.n do
    local target = out[i]
    if target.number == UNVISITED then
      last_id = self:do_dfs(target, last_id + 1)
    end
  end
  current_node.last = last_id
  self.total = self.total + current * last_id
  return last_id
end

-- AT RUN TIME
local nodes = {}
for i = 1, N do nodes[i] = Node.new(i) end
for i = 1, N do
  local node = nodes[i]
  node:add_out_edge(nodes[(i * 7) % N + 1])
  if i % 3 == 0 then node:add_out_edge(nodes[(i * 13) % N + 1]) end
  if i < N then node:add_out_edge(nodes[i + 1]) end
end

local walk = setmetatable({total = 0}, Walk)
for _ = 1, tonumber(arg[1]) do
  for i = 1, N do nodes[i].number = UNVISITED end
  walk:do_dfs(nodes[1], 1)
end
print(walk.total)
