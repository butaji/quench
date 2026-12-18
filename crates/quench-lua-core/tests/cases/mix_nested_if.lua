local function classify(n)
  if n < 0 then
    if n < -10 then return "very negative" else return "negative" end
  elseif n == 0 then
    return "zero"
  else
    if n > 10 then return "large" end
    return "small"
  end
end
print(classify(-20), classify(-3), classify(0), classify(5), classify(50))
