local function notify()
    print("called")
end

local function emit(value)
    print(value)
end

emit("kept", notify())
