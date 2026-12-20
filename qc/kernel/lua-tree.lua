-- The edge's printer (a tree node is a table or, for the QC records the grammar builds, userdata): the Lua tree of qc/lua-grammar.qc as KQ quoted data text. The chunk returns
-- `node`, so node(tree) is the text. A node {tag, line, kid...} prints as (tag kid...), its line
-- dropped. A kid prints as: a node, its text; an integer, its digits; a float, its digits with a
-- point (so KQ reads a float); a boolean, #t or #f; a string, a symbol with its text, except the
-- string of a "str" node, which prints its bytes as ints, (str 104 105), since Lua strings may hold
-- spaces and any byte. Dropped: the chunk's line and facts (only its block prints), and a func
-- node's debug name.
local node

local function bytes(s)
  local out = {}
  for i = 1, #s do out[#out + 1] = ' ' .. string.byte(s, i) end
  return table.concat(out)
end

local function float(f)
  local s = string.format('%.17g', f)
  if not s:find('[.en]') then s = s .. '.0' end
  return s
end

local function kid(k, tag)
  local t = type(k)
  if t == 'table' or t == 'userdata' then return ' ' .. node(k)
  elseif t == 'string' then
    if tag == 'str' then return bytes(k) end
    return ' ' .. k
  elseif t == 'number' then
    if math.type(k) == 'integer' then return ' ' .. tostring(k) end
    return ' ' .. float(k)
  elseif t == 'boolean' then return k and ' #t' or ' #f'
  end
  return ' ()'
end

node = function (n)
  local tag = n[1]
  local last = #n
  if tag == 'chunk' then last = 3 elseif tag == 'func' then last = #n - 1 end
  local parts = {'(', tag}
  for i = 3, last do parts[#parts + 1] = kid(n[i], tag) end
  parts[#parts + 1] = ')'
  return table.concat(parts)
end

return node
