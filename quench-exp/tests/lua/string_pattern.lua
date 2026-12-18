local function err(f, ...)
  local ok, m = pcall(f, ...)
  if ok then return "ok" end
  return (tostring(m):gsub("'string%.", "'"))
end
print(string.find("hello world", "o w"))
print(string.find("hello world", "(o)(%s)(w)"))
print(string.find("hello", "l+"), string.find("hello", "x*"))
print(string.find("abc123def", "%d+"), string.find("a.b", ".", 1, true))
print(string.find("hello", "()ll()"))
print(string.find("f(a(b)c)d", "%b()"))
print(string.find("THE (quick) fox", "%f[%a]%a+"))
print(string.find("abcabc", "(abc)%1"), string.find("abcab", "(abc)%1"))
print(string.find("key = value", "(%w+)%s*=%s*(%w+)"))
print(string.find("zz", "[a-c]"), string.find("b", "[a-c]"), string.find("a]b", "[]]"))
print(string.find("x^y", "[^%a]"), string.find("a-b", "[%-]"))
print(string.find("abc", "^b"), string.find("abc", "c$"), string.find("a$c", "a$c"))
print(string.find("", ""), string.find("abc", ""), string.find("abc", "$"))
print(string.find("abc", "b", 10), string.find("abc", "", 4), string.find("abc", "c", -1))
print(string.match("  padded  ", "^%s*(.-)%s*$"))
print(string.match("2024-01-15", "(%d+)-(%d+)-(%d+)"))
print(string.match("hello", "xyz"), string.match("hello", "(h)(e)"))
print(string.match("a1b2", "%a%d"), string.match("0xFF", "%x+"), string.match("tab\there", "%c"))
print(string.match("key=val", "()=()"))
print(err(string.find, "a", "(a"))
print(err(string.find, "a", "%"))
print(err(string.find, "a", "[a"))
print(err(string.find, "a", "%1"))
print(err(string.find, "a", "%f"))
local words = {}
for w in string.gmatch("the quick  brown fox", "%a+") do words[#words + 1] = w end
print(#words, table.concat(words, ","))
local pairs_ = {}
for k, v in string.gmatch("a=1, b=2, c=3", "(%w+)=(%w+)") do pairs_[#pairs_ + 1] = k .. v end
print(table.concat(pairs_, ";"))
local n = 0
for _ in string.gmatch("abc", "") do n = n + 1 end
print(n)
