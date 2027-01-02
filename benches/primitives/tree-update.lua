-- CD: a red-black tree of keys. Each round puts 200 keys in, then takes them out in another order, with rotations. One step: one put or one remove.
local function tree_minimum (x)
  local current = x
  while current.left do
    current = current.left
  end
  return current
end

local Node = {}
Node.__index = Node

function Node.new (key, value)
  return setmetatable({key = key, value = value, left = nil, right = nil, parent = nil, color = 'red'}, Node)
end

function Node:successor ()
  local x = self
  if x.right then
    return tree_minimum(x.right)
  end
  local y = x.parent
  while y and x == y.right do
    x = y
    y = y.parent
  end
  return y
end

local RedBlackTree = {}
RedBlackTree.__index = RedBlackTree

function RedBlackTree.new ()
  return setmetatable({root = nil}, RedBlackTree)
end

function RedBlackTree:put (key, value)
  local y = nil
  local x = self.root
  while x do
    y = x
    if key < x.key then
      x = x.left
    elseif key > x.key then
      x = x.right
    else
      x.value = value
      return
    end
  end

  local z = Node.new(key, value)
  z.parent = y
  if not y then
    self.root = z
  elseif key < y.key then
    y.left = z
  else
    y.right = z
  end

  x = z
  while x ~= self.root and x.parent.color == 'red' do
    if x.parent == x.parent.parent.left then
      local y = x.parent.parent.right
      if y and y.color == 'red' then
        x.parent.color = 'black'
        y.color = 'black'
        x.parent.parent.color = 'red'
        x = x.parent.parent
      else
        if x == x.parent.right then
          x = x.parent
          self:left_rotate(x)
        end
        x.parent.color = 'black'
        x.parent.parent.color = 'red'
        self:right_rotate(x.parent.parent)
      end
    else
      local y = x.parent.parent.left
      if y and y.color == 'red' then
        x.parent.color = 'black'
        y.color = 'black'
        x.parent.parent.color = 'red'
        x = x.parent.parent
      else
        if x == x.parent.left then
          x = x.parent
          self:right_rotate(x)
        end
        x.parent.color = 'black'
        x.parent.parent.color = 'red'
        self:left_rotate(x.parent.parent)
      end
    end
  end
  self.root.color = 'black'
end

function RedBlackTree:find_node (key)
  local current = self.root
  while current do
    if key == current.key then
      return current
    elseif key < current.key then
      current = current.left
    else
      current = current.right
    end
  end
  return nil
end

function RedBlackTree:remove (key)
  local z = self:find_node(key)
  if not z then
    return nil
  end

  local y
  if not z.left or not z.right then
    y = z
  else
    y = z:successor()
  end

  local x
  if y.left then
    x = y.left
  else
    x = y.right
  end

  local x_parent
  if x then
    x.parent = y.parent
    x_parent = x.parent
  else
    x_parent = y.parent
  end

  if not y.parent then
    self.root = x
  elseif y == y.parent.left then
    y.parent.left = x
  else
    y.parent.right = x
  end

  if y ~= z then
    if y.color == 'black' then
      self:remove_fixup(x, x_parent)
    end
    y.parent = z.parent
    y.color = z.color
    y.left = z.left
    y.right = z.right
    if z.left then
      z.left.parent = y
    end
    if z.right then
      z.right.parent = y
    end
    if z.parent then
      if z.parent.left == z then
        z.parent.left = y
      else
        z.parent.right = y
      end
    else
      self.root = y
    end
  elseif y.color == 'black' then
    self:remove_fixup(x, x_parent)
  end
  return z.value
end

function RedBlackTree:left_rotate (x)
  local y = x.right
  x.right = y.left
  if y.left then
    y.left.parent = x
  end
  y.parent = x.parent
  if not x.parent then
    self.root = y
  elseif x == x.parent.left then
    x.parent.left = y
  else
    x.parent.right = y
  end
  y.left = x
  x.parent = y
end

function RedBlackTree:right_rotate (y)
  local x = y.left
  y.left = x.right
  if x.right then
    x.right.parent = y
  end
  x.parent = y.parent
  if not y.parent then
    self.root = x
  elseif y == y.parent.left then
    y.parent.left = x
  else
    y.parent.right = x
  end
  x.right = y
  y.parent = x
end

function RedBlackTree:remove_fixup (x, x_parent)
  while x ~= self.root and (not x or x.color == 'black') do
    if x == x_parent.left then
      local w = x_parent.right
      if w.color == 'red' then
        w.color = 'black'
        x_parent.color = 'red'
        self:left_rotate(x_parent)
        w = x_parent.right
      end
      if (not w.left or w.left.color == 'black') and (not w.right or w.right.color == 'black') then
        w.color = 'red'
        x = x_parent
        x_parent = x.parent
      else
        if not w.right or w.right.color == 'black' then
          w.left.color = 'black'
          w.color = 'red'
          self:right_rotate(w)
          w = x_parent.right
        end
        w.color = x_parent.color
        x_parent.color = 'black'
        if w.right then
          w.right.color = 'black'
        end
        self:left_rotate(x_parent)
        x = self.root
        x_parent = x.parent
      end
    else
      local w = x_parent.left
      if w.color == 'red' then
        w.color = 'black'
        x_parent.color = 'red'
        self:right_rotate(x_parent)
        w = x_parent.left
      end
      if (not w.right or w.right.color == 'black') and (not w.left or w.left.color == 'black') then
        w.color = 'red'
        x = x_parent
        x_parent = x.parent
      else
        if not w.left or w.left.color == 'black' then
          w.right.color = 'black'
          w.color = 'red'
          self:left_rotate(w)
          w = x_parent.left
        end
        w.color = x_parent.color
        x_parent.color = 'black'
        if w.left then
          w.left.color = 'black'
        end
        self:right_rotate(x_parent)
        x = self.root
        x_parent = x.parent
      end
    end
  end
  if x then
    x.color = 'black'
  end
end

-- AT RUN TIME
local keys, sum = {}, 0
for _ = 1, tonumber(arg[1]) do
  local tree = RedBlackTree.new()
  local x = 7
  for i = 1, 200 do
    x = (x * 1103 + 12345) % 65536
    keys[i] = x
    tree:put(x, i)
  end
  for i = 1, 200 do
    sum = sum + (tree:remove(keys[((i - 1) * 67) % 200 + 1]) or 0)
  end
end
print(sum)
