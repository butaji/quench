local version = _VERSION
if version < 'Lua 5.3' then
    error("old")
else
    print(version)
end
