
        local function t(v) return v and "T" or "F" end
        print(t(nil), t(false), t(true), t(0), t(""), t(0.0), t({}))
        print(not nil, not false, not 0, not "")
        print(false or 0 and "" or "x", (nil or 42) .. "!")
    