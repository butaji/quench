print(string.find("hello world", "o w"), string.find("a.b", ".", 1, true))
print(string.find("abc", "(b)(c)"), string.match("key=val", "(%w+)=(%w+)"))
print(string.match("  trim  ", "^%s*(.-)%s*$") .. "|", string.find("abc", "x"))
print(string.match("2024-01-15", "(%d+)-(%d+)-(%d+)"))
