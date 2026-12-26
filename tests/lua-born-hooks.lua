-- A line hook sees every statement, also one that sets a field right after its table was made.
local lines = {}
local function made(n)
  local t = {}
  t.a = n
  t.b = 2
  return t
end
debug.sethook(function(_, l) lines[#lines + 1] = l end, 'l')
made(1)
debug.sethook()
assert(table.concat(lines, ' '):find('4 5 6 7'), table.concat(lines, ' '))
local late = load("local function f()\nlocal t = {}\nt.a = 1\nreturn t\nend\nreturn f")()
lines = {}
debug.sethook(function(_, l) lines[#lines + 1] = l end, 'l')
late()
debug.sethook()
assert(table.concat(lines, ' '):find('2 3 4'), table.concat(lines, ' '))
print('ok')
