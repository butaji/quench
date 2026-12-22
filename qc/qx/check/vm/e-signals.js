function f(x){for(;;){return x}}print(["break","return","normal","error","yield"].every(x=>f(x)===x)?"ok":"bad")
