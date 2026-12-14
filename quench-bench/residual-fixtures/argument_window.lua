local methods = {}

function methods:choose(flag)
    if flag then return "present" end
    return "absent"
end

function methods:write(prefix, value)
    print(prefix)
    print(value)
end

methods:write("chosen", methods:choose(arg[1]))
