const N=2000
const t=("a"+"\u0316\u0301".repeat(N)).normalize("NFD")
const u=("a"+"\u0301\u0316\u0327".repeat(N)).normalize("NFC")
print(t.length===2*N+1&&t[N]==="\u0316"&&t[N+1]==="\u0301"&&u.length===3*N?"ok":"bad "+t.length+" "+u.length)
