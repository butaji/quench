;; Linux x86-64 runtime for C-convention LLVM output.
(def LLVM-LINUX "
declare i32 @_setjmp(ptr) returns_twice
declare void @_longjmp(ptr, i32) noreturn
declare void @abort() noreturn
declare void @llvm.trap() cold noreturn nounwind

define internal i64 @sys(i64 %n, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f) {
entry:
  %r = call i64 asm sideeffect \"syscall\", \"={rax},0,{rdi},{rsi},{rdx},{r10},{r8},{r9},~{rcx},~{r11},~{memory}\"(i64 %n, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r
}

define internal i64 @caught(i64 %n, i64 %x) {
entry:
  %frame = alloca [128 x i8], align 16
  %base = load i64, ptr @base
  %slotnum = add i64 %base, 16
  %slot = inttoptr i64 %slotnum to ptr
  %prev = load i64, ptr %slot, align 8
  %oldtop = load i64, ptr @top, align 8
  %selfp = getelementptr i8, ptr %frame, i64 0
  %topp = getelementptr i8, ptr %frame, i64 8
  %env = getelementptr i8, ptr %frame, i64 16
  %prevp = getelementptr i8, ptr %frame, i64 96
  %frameint = ptrtoint ptr %frame to i64
  store i64 %frameint, ptr %selfp, align 8
  store i64 %oldtop, ptr %topp, align 8
  store i64 %prev, ptr %prevp, align 8
  store i64 %frameint, ptr %slot, align 8
  %again = call i32 @_setjmp(ptr %env)
  %first = icmp eq i32 %again, 0
  br i1 %first, label %run, label %caught
run:
  %fn = call ptr @entry(i64 %n)
  %result = call i64 %fn(i64 %x, i64 0, i64 0, i64 0, i64 0, i64 0, i64 0, i64 0)
  store i64 %oldtop, ptr @top, align 8
  %prevp2 = getelementptr i8, ptr %frame, i64 96
  %prev2 = load i64, ptr %prevp2, align 8
  store i64 %prev2, ptr %slot, align 8
  ret i64 %result
caught:
  %valuep = getelementptr i8, ptr %frame, i64 120
  %value = load i64, ptr %valuep, align 8
  store i64 %oldtop, ptr @top, align 8
  %prevp3 = getelementptr i8, ptr %frame, i64 96
  %prev3 = load i64, ptr %prevp3, align 8
  store i64 %prev3, ptr %slot, align 8
  ret i64 %value
}

define internal void @thrown(i64 %x) noreturn {
entry:
  %base = load i64, ptr @base
  %slotnum = add i64 %base, 16
  %slot = inttoptr i64 %slotnum to ptr
  %frameint = load i64, ptr %slot, align 8
  %hasframe = icmp ne i64 %frameint, 0
  br i1 %hasframe, label %inspect, label %missing
missing:
  call void @abort()
  unreachable
inspect:
  %frame = inttoptr i64 %frameint to ptr
  %topp = getelementptr i8, ptr %frame, i64 8
  %savedtop = load i64, ptr %topp, align 8
  store i64 %savedtop, ptr @top, align 8
  %selfp = getelementptr i8, ptr %frame, i64 0
  %self = load i64, ptr %selfp, align 8
  %copied = icmp ne i64 %self, %frameint
  br i1 %copied, label %resume, label %jump
jump:
  %valuep = getelementptr i8, ptr %frame, i64 120
  store i64 %x, ptr %valuep, align 8
  %env = getelementptr i8, ptr %frame, i64 16
  call void @_longjmp(ptr %env, i32 1)
  unreachable
resume:
  %livedp = getelementptr i8, ptr %frame, i64 112
  %lived = load i64, ptr %livedp, align 8
  %fn = call ptr @entry(i64 %lived)
  ;; The copied record ends at b, which holds T-NEXT/T-RECORD. Keep the
  ;; call stack arguments at b-16 and b-8, below that thread header.
  %stackint = add i64 %frameint, -16
  %stack = inttoptr i64 %stackint to ptr
  store i64 0, ptr %stack, align 8
  %arg8 = getelementptr i8, ptr %stack, i64 8
  store i64 0, ptr %arg8, align 8
  call void asm sideeffect \"movq $0, %rsp; xorq %rsi, %rsi; xorq %rdx, %rdx; xorq %rcx, %rcx; xorq %r8, %r8; xorq %r9, %r9; xorq %r10, %r10; xorq %r11, %r11; callq *%rax; ud2\", \"{r11},{rax},{rdi},~{rsi},~{rdx},~{rcx},~{r8},~{r9},~{r10},~{memory}\"(ptr %stack, ptr %fn, i64 %x)
  unreachable
}

")
