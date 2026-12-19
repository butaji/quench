local function err(f, ...)
  local ok, m = pcall(f, ...)
  if ok then return "ok" end
  return (tostring(m):gsub("'string%.", "'"))
end
local s = "hello world"
print(#s, s:len(), s:sub(1, 5), s:sub(-5), s:sub(-100, 3), s:sub(5, 2) == "")
print(s:sub(0), s:sub(3, -3), s:sub(12), ("x"):sub(2, 1) == "")
print(s:byte(1), s:byte(-1), s:byte(2, 4))
print(s:byte(100), select("#", s:byte(100)), string.char(72, 105, 33))
print(("ab"):rep(3), ("ab"):rep(3, ","), ("x"):rep(0), ("x"):rep(-1) == "")
print(s:reverse(), s:upper(), ("MiXeD"):lower())
print(string.len(""), string.len("\0a\0"), ("%d"):rep(2, "-"))
print(string.sub(1234, 2, 3), string.len(12.5), string.upper(3.5))
print(err(string.char, 256))
print(err(string.sub))
print(select("#", string.byte("")), string.format("%s", s:sub(2, 3)))
local t = {}
for i = 1, 3 do t[#t + 1] = s:sub(i, i):upper() end
print(table.concat(t))
