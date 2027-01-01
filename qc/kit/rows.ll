; What each row of a program (qc/core/rows.qc) means in LLVM IR, one function for each, and how a finished program begins when LLVM made its code. Read in front of
; what qc/kit/llvm.qc writes: %d is the place of the row's result, %a and %b of its values, all in memory until LLVM makes values of them.
target datalayout = "e-m:e-p270:32:32-p271:32:32-p272:64:64-i64:64-i128:128-f80:128-n8:16:32:64-S128"
target triple = "x86_64-pc-linux-gnu"
@T = external hidden global i8          ; the table of functions, where the program's memory begins
@handler = hidden global i64 0         ; of signals: see `on_signal`
declare void @llvm.assume(i1)
declare double @llvm.sqrt.f64(double)
declare double @llvm.floor.f64(double)
declare i64 @llvm.cttz.i64(i64, i1)
declare i64 @llvm.x86.sse2.cvttsd2si64(<2 x double>)

define internal void @O1(ptr %d, ptr %a) #2 {
  %x = load i64, ptr %a
  store i64 %x, ptr %d
  ret void
}
define internal void @O54(ptr %d, ptr %a) #2 {
  %x = load i64, ptr %a
  store i64 %x, ptr %d
  ret void
}
define internal void @O13(ptr %m, ptr %d) #2 {
  %x = ptrtoint ptr %m to i64
  store i64 %x, ptr %d
  ret void
}
define internal void @O15(ptr %a) #2 {
  %x = load i64, ptr %a
  call void asm sideeffect "movq T+16(%rip), %rsp\0A\09ret", "{rax},~{memory},~{dirflag},~{fpsr},~{flags}"(i64 %x)
  unreachable
}
define internal void @O16(ptr %d, ptr %a, i64 %n) #2 {
  %x = load i64, ptr %a
  %y = add i64 %x, %n
  %p = inttoptr i64 %y to ptr
  %z = load i8, ptr %p, align 1
  %w = zext i8 %z to i64
  store i64 %w, ptr %d
  ret void
}
define internal void @O17(ptr %d, ptr %a, i64 %n) #2 {
  %x = load i64, ptr %a
  %y = add i64 %x, %n
  %p = inttoptr i64 %y to ptr
  %z = load i16, ptr %p, align 1
  %w = zext i16 %z to i64
  store i64 %w, ptr %d
  ret void
}
define internal void @O18(ptr %d, ptr %a, i64 %n) #2 {
  %x = load i64, ptr %a
  %y = add i64 %x, %n
  %p = inttoptr i64 %y to ptr
  %z = load i32, ptr %p, align 1
  %w = zext i32 %z to i64
  store i64 %w, ptr %d
  ret void
}
define internal void @O19(ptr %d, ptr %a, i64 %n) #2 {
  %x = load i64, ptr %a
  %y = add i64 %x, %n
  %p = inttoptr i64 %y to ptr
  %z = load i64, ptr %p, align 1
  store i64 %z, ptr %d
  ret void
}
define internal void @O39(ptr %d, ptr %a, i64 %n) #2 {
  %x = load i64, ptr %a
  %y = add i64 %x, %n
  %p = inttoptr i64 %y to ptr
  %z = load i64, ptr %p, align 1
  store i64 %z, ptr %d
  ret void
}
define internal void @O20(ptr %d, ptr %a, i64 %n) #2 {
  %x = load i64, ptr %a
  %y = add i64 %x, %n
  %p = inttoptr i64 %y to ptr
  %z = load i64, ptr %d
  %w = trunc i64 %z to i8
  store i8 %w, ptr %p, align 1
  ret void
}
define internal void @O21(ptr %d, ptr %a, i64 %n) #2 {
  %x = load i64, ptr %a
  %y = add i64 %x, %n
  %p = inttoptr i64 %y to ptr
  %z = load i64, ptr %d
  %w = trunc i64 %z to i16
  store i16 %w, ptr %p, align 1
  ret void
}
define internal void @O22(ptr %d, ptr %a, i64 %n) #2 {
  %x = load i64, ptr %a
  %y = add i64 %x, %n
  %p = inttoptr i64 %y to ptr
  %z = load i64, ptr %d
  %w = trunc i64 %z to i32
  store i32 %w, ptr %p, align 1
  ret void
}
define internal void @O23(ptr %d, ptr %a, i64 %n) #2 {
  %x = load i64, ptr %a
  %y = add i64 %x, %n
  %p = inttoptr i64 %y to ptr
  %z = load i64, ptr %d
  store i64 %z, ptr %p, align 1
  ret void
}
define internal void @O24(ptr %d, ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %z = add i64 %x, %y
  store i64 %z, ptr %d
  ret void
}
define internal void @O25(ptr %d, ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %z = sub i64 %x, %y
  store i64 %z, ptr %d
  ret void
}
define internal void @O26(ptr %d, ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %z = mul i64 %x, %y
  store i64 %z, ptr %d
  ret void
}
define internal void @O27(ptr %d, ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %z = sdiv i64 %x, %y
  store i64 %z, ptr %d
  ret void
}
define internal void @O28(ptr %d, ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %z = srem i64 %x, %y
  store i64 %z, ptr %d
  ret void
}
define internal void @O30(ptr %d, ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %z = and i64 %x, %y
  store i64 %z, ptr %d
  ret void
}
define internal void @O31(ptr %d, ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %z = or i64 %x, %y
  store i64 %z, ptr %d
  ret void
}
define internal void @O32(ptr %d, ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %z = xor i64 %x, %y
  store i64 %z, ptr %d
  ret void
}
define internal void @O29(ptr %d, ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %u = sext i64 %x to i128
  %v = sext i64 %y to i128
  %m = mul i128 %u, %v
  %h = lshr i128 %m, 64
  %z = trunc i128 %h to i64
  store i64 %z, ptr %d
  ret void
}
define internal void @O33(ptr %d, ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %k = and i64 %y, 63
  %z = shl i64 %x, %k
  store i64 %z, ptr %d
  ret void
}
define internal void @O34(ptr %d, ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %k = and i64 %y, 63
  %z = lshr i64 %x, %k
  store i64 %z, ptr %d
  ret void
}
define internal void @O35(ptr %d, ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %k = and i64 %y, 63
  %z = ashr i64 %x, %k
  store i64 %z, ptr %d
  ret void
}
define internal void @O36(ptr %d, ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %c = icmp eq i64 %x, %y
  %z = zext i1 %c to i64
  store i64 %z, ptr %d
  ret void
}
define internal void @O37(ptr %d, ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %c = icmp slt i64 %x, %y
  %z = zext i1 %c to i64
  store i64 %z, ptr %d
  ret void
}
define internal void @O38(ptr %d, ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %c = icmp ult i64 %x, %y
  %z = zext i1 %c to i64
  store i64 %z, ptr %d
  ret void
}
define internal void @O40(ptr %d, ptr %a, ptr %b) #2 {
  %x = load double, ptr %a
  %y = load double, ptr %b
  %z = fadd double %x, %y
  store double %z, ptr %d
  ret void
}
define internal void @O41(ptr %d, ptr %a, ptr %b) #2 {
  %x = load double, ptr %a
  %y = load double, ptr %b
  %z = fsub double %x, %y
  store double %z, ptr %d
  ret void
}
define internal void @O42(ptr %d, ptr %a, ptr %b) #2 {
  %x = load double, ptr %a
  %y = load double, ptr %b
  %z = fmul double %x, %y
  store double %z, ptr %d
  ret void
}
define internal void @O43(ptr %d, ptr %a, ptr %b) #2 {
  %x = load double, ptr %a
  %y = load double, ptr %b
  %z = fdiv double %x, %y
  store double %z, ptr %d
  ret void
}
define internal void @O45(ptr %d, ptr %a, ptr %b) #2 {
  %x = load double, ptr %a
  %y = load double, ptr %b
  %c = fcmp oeq double %x, %y
  %z = zext i1 %c to i64
  store i64 %z, ptr %d
  ret void
}
define internal void @O46(ptr %d, ptr %a, ptr %b) #2 {
  %x = load double, ptr %a
  %y = load double, ptr %b
  %c = fcmp olt double %x, %y
  %z = zext i1 %c to i64
  store i64 %z, ptr %d
  ret void
}
define internal void @O47(ptr %d, ptr %a, ptr %b) #2 {
  %x = load double, ptr %a
  %y = load double, ptr %b
  %c = fcmp ole double %x, %y
  %z = zext i1 %c to i64
  store i64 %z, ptr %d
  ret void
}
define internal void @O44(ptr %d, ptr %a) #2 {
  %x = load double, ptr %a
  %z = call double @llvm.sqrt.f64(double %x)
  store double %z, ptr %d
  ret void
}
define internal void @O50(ptr %d, ptr %a) #2 {
  %x = load double, ptr %a
  %z = call double @llvm.floor.f64(double %x)
  store double %z, ptr %d
  ret void
}
define internal void @O48(ptr %d, ptr %a) #2 {
  %x = load i64, ptr %a
  %z = sitofp i64 %x to double
  store double %z, ptr %d
  ret void
}
define internal void @O49(ptr %d, ptr %a) #2 {
  %x = load double, ptr %a
  %v = insertelement <2 x double> zeroinitializer, double %x, i32 0
  %z = call i64 @llvm.x86.sse2.cvttsd2si64(<2 x double> %v)
  store i64 %z, ptr %d
  ret void
}
define internal void @O61(ptr %d, ptr %a) #2 {
  %x = load i64, ptr %a
  %z = call i64 @llvm.cttz.i64(i64 %x, i1 false)
  store i64 %z, ptr %d
  ret void
}
define internal void @O53(ptr %d) #2 {
  store i64 ptrtoint (ptr @T to i64), ptr %d
  ret void
}
define internal void @O56(ptr %V, ptr %a) #2 {
  %x = load i64, ptr %a
  store i64 %x, ptr %V
  ret void
}
define internal void @O59(ptr %V, ptr %a) #2 {
  %x = load i64, ptr %a
  store i64 %x, ptr %V
  ret void
}
define internal void @O52(ptr %V, ptr %d, ptr %a) #2 {
  %many = load i64, ptr %a
  %v = load ptr, ptr %V
  %w = ptrtoint ptr %v to i64
  store i64 %w, ptr %d
  %none = icmp eq i64 %many, 0
  br i1 %none, label %end, label %next
  next:
  %k = phi i64 [0, %0], [%l, %next]
  %p = getelementptr i64, ptr %v, i64 %k
  store i64 0, ptr %p
  %l = add i64 %k, 1
  %c = icmp ult i64 %l, %many
  br i1 %c, label %next, label %end
  end:
  %t = getelementptr i64, ptr %v, i64 %many
  store ptr %t, ptr %V
  ret void
}
; Conditions, and what is known of a value.
define internal i1 @TRUE(ptr %a) #2 {
  %x = load i64, ptr %a
  %c = icmp ne i64 %x, 0
  ret i1 %c
}
define internal void @BETWEEN(ptr %a, i64 %lo, i64 %hi) #2 {
  %x = load i64, ptr %a
  %c = icmp sge i64 %x, %lo
  %e = icmp sle i64 %x, %hi
  %k = and i1 %c, %e
  call void @llvm.assume(i1 %k)
  ret void
}
define internal void @TWINS(ptr %a, ptr %b) #2 {
  %x = load i64, ptr %a
  %y = load i64, ptr %b
  %u = or i64 %x, 1
  %v = or i64 %y, 1
  %c = icmp eq i64 %u, %v
  call void @llvm.assume(i1 %c)
  ret void
}
; The stack of values: %V is the place of its top.
define internal ptr @TOP(ptr %V, i64 %k) #2 {
  %v = load ptr, ptr %V
  %p = getelementptr i64, ptr %v, i64 %k
  ret ptr %p
}
define internal void @KEPT(ptr %V, i64 %k, ptr %r) #2 {
  %v = load ptr, ptr %V
  %p = getelementptr i64, ptr %v, i64 %k
  %x = load i64, ptr %r
  store i64 %x, ptr %p
  ret void
}
define internal void @TAKEN(ptr %V, i64 %k, ptr %r) #2 {
  %v = load ptr, ptr %V
  %p = getelementptr i64, ptr %v, i64 %k
  %x = load i64, ptr %p
  store i64 %x, ptr %r
  ret void
}
define internal void @CLEARED(ptr %V, i64 %k) #2 {
  %v = load ptr, ptr %V
  %p = getelementptr i64, ptr %v, i64 %k
  store i64 0, ptr %p
  ret void
}
define internal void @VALS(ptr %V, ptr %d, i64 %k) #2 {
  %v = load ptr, ptr %V
  %p = getelementptr i64, ptr %v, i64 %k
  %x = ptrtoint ptr %p to i64
  store i64 %x, ptr %d
  ret void
}
define internal ptr @CODE(ptr %a) #2 {
  %n = load i64, ptr %a
  %o = shl i64 %n, 6
  %q = add i64 %o, 24
  %p = getelementptr i8, ptr @T, i64 %q
  %c = load ptr, ptr %p
  ret ptr %c
}

; `catch` leaves on the stack where to go on, the stack of values and the catch around it, as the machine code does (qc/print/x86.qc `catch-call`), and a throw
; goes there. Who calls keeps rbp. The stack of values behind it is the one that was left there: a new coroutine begins in a copy of that, with one of its own.
declare hidden preserve_nonecc {i64, ptr} @catcher(ptr, i64, i64)
module asm "catcher: push %rbp; push %rbp; push T+16(%rip); push %r12; lea 1f(%rip), %rax; push %rax; mov %rsp, T+16(%rip); lea T(%rip), %rax; shl $6, %r13"
module asm "mov 24(%rax,%r13), %rax; mov %r14, %r13; call *%rax; add $8, %rsp; 1: pop %rdx; pop T+16(%rip); pop %rbp; pop %rbp; ret"
define internal void @CATCH(ptr %V, ptr %d, ptr %f, ptr %x, i64 %k) #2 {
  %v = load ptr, ptr %V
  %t = getelementptr i64, ptr %v, i64 %k
  %g = load i64, ptr %f
  %y = load i64, ptr %x
  %got = call preserve_nonecc {i64, ptr} @catcher(ptr %t, i64 %g, i64 %y)
  %value = extractvalue {i64, ptr} %got, 0
  %values = extractvalue {i64, ptr} %got, 1
  %m = sub i64 0, %k
  %w = getelementptr i64, ptr %values, i64 %m
  store ptr %w, ptr %V
  store i64 %value, ptr %d
  ret void
}

; A handler of signals is a function of the program: it finds its arguments where one in C does, and the values of the innermost catch.
declare hidden void @on_signal()
module asm "on_signal: mov T+16(%rip), %rax; mov 8(%rax), %r12; mov %rdi, %r13; mov %rsi, %r14; jmp *handler(%rip)"
define internal i64 @SYS(ptr %none, i64 %n, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f, i64 %no) #2 {
  %s = icmp eq i64 %n, 13
  br i1 %s, label %signal, label %go
  signal:
  %p = inttoptr i64 %b to ptr
  %h = load i64, ptr %p
  store i64 %h, ptr @handler
  store i64 ptrtoint (ptr @on_signal to i64), ptr %p
  br label %go
  go:
  %r = call i64 asm sideeffect "syscall", "={rax},0,{rdi},{rsi},{rdx},{r10},{r8},{r9},~{rcx},~{r11},~{memory},~{dirflag},~{fpsr},~{flags}"(i64 %n, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r
}

; The image lies where the system has put it. The stack of values begins 3 GiB behind the table, and what `main` gives is how the program ends.
module asm ".globl _start; _start: mov %rsp, %r13; lea T(%rip), %r12; mov $0xc0000000, %eax; add %rax, %r12; and $-16, %rsp; call begun; mov %eax, %edi; mov $231, %eax; syscall"
attributes #0 = { "no-builtins" nounwind "target-cpu"="x86-64-v3" "no-trapping-math"="true" }
attributes #1 = { "no-builtins" nounwind "target-cpu"="x86-64-v3" "no-trapping-math"="true" cold noinline }
attributes #2 = { "no-builtins" nounwind "target-cpu"="x86-64-v3" "no-trapping-math"="true" alwaysinline }
!0 = !{!"branch_weights", i32 1, i32 999}
!1 = !{!"branch_weights", i32 999, i32 1}
