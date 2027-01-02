;; Darwin arm64 runtime for C-convention LLVM output.
(def LLVM-DARWIN "
declare i32 @setjmp(ptr) returns_twice
declare void @longjmp(ptr, i32) noreturn
declare i32 @clock_gettime(i32, ptr)
declare void @abort() noreturn
declare void @llvm.trap() cold noreturn nounwind

define internal i64 @darwin_syscall(i64 %n, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f) {
entry:
  %r = call i64 asm sideeffect \"svc #0x80\\0Ab.cc 1f\\0Aneg x0, x0\\0A1:\", \"={x0},{x16},{x0},{x1},{x2},{x3},{x4},{x5},~{cc},~{memory}\"(i64 %n, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r
}

define internal i64 @sys(i64 %n, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f) {
entry:
  %is_cg = icmp eq i64 %n, 228
  br i1 %is_cg, label %cg, label %dispatch
cg:
  %is_mono = icmp eq i64 %a, 1
  %clk64 = select i1 %is_mono, i64 6, i64 %a
  %clk = trunc i64 %clk64 to i32
  %tsp = inttoptr i64 %b to ptr
  %cgr = call i32 @clock_gettime(i32 %clk, ptr %tsp)
  %cgr64 = sext i32 %cgr to i64
  ret i64 %cgr64
dispatch:
  %is_open = icmp eq i64 %n, 2
  %is_mmap = icmp eq i64 %n, 9
  br i1 %is_open, label %do_open, label %check_mmap
do_open:
  %oc = icmp eq i64 %b, 577
  %b2 = select i1 %oc, i64 1537, i64 %b
  %or = call i64 @darwin_syscall(i64 5, i64 %a, i64 %b2, i64 %c, i64 0, i64 0, i64 0)
  ret i64 %or
check_mmap:
  br i1 %is_mmap, label %do_mmap, label %other
do_mmap:
  %ma = and i64 %d, 32
  %has_anon = icmp ne i64 %ma, 0
  %d1 = and i64 %d, -16417
  %d2 = select i1 %has_anon, i64 4096, i64 0
  %d3 = or i64 %d1, %d2
  %mr = call i64 @darwin_syscall(i64 197, i64 %a, i64 %b, i64 %c, i64 %d3, i64 %e, i64 %f)
  ret i64 %mr
other:
  switch i64 %n, label %bad [
    i64 0, label %s_read
    i64 1, label %s_write
    i64 3, label %s_close
    i64 5, label %s_fstat
    i64 8, label %s_lseek
    i64 10, label %s_mprotect
    i64 11, label %s_munmap
    i64 13, label %s_ok
    i64 20, label %s_writev
    i64 131, label %s_ok
    i64 28, label %s_madvise
    i64 41, label %s_socket
    i64 43, label %s_accept
    i64 49, label %s_bind
    i64 50, label %s_listen
    i64 54, label %s_setsockopt
    i64 72, label %s_fcntl
    i64 231, label %s_exit
    i64 362, label %s_kqueue
    i64 363, label %s_kevent
  ]
s_read:
  %r0 = call i64 @darwin_syscall(i64 3, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r0
s_write:
  %r1 = call i64 @darwin_syscall(i64 4, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r1
s_close:
  %r3 = call i64 @darwin_syscall(i64 6, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r3
s_fstat:
  %r5 = call i64 @darwin_syscall(i64 339, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r5
s_lseek:
  %r8 = call i64 @darwin_syscall(i64 199, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r8
s_mprotect:
  %r10 = call i64 @darwin_syscall(i64 74, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r10
s_munmap:
  %r11 = call i64 @darwin_syscall(i64 73, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r11
s_writev:
  %r20 = call i64 @darwin_syscall(i64 121, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r20
s_madvise:
  %r28 = call i64 @darwin_syscall(i64 75, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r28
s_socket:
  %r41 = call i64 @darwin_syscall(i64 97, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r41
s_accept:
  %r43 = call i64 @darwin_syscall(i64 30, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r43
s_bind:
  %r49 = call i64 @darwin_syscall(i64 104, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r49
s_listen:
  %r50 = call i64 @darwin_syscall(i64 106, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r50
s_setsockopt:
  %r54 = call i64 @darwin_syscall(i64 105, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r54
s_fcntl:
  %r72 = call i64 @darwin_syscall(i64 92, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r72
s_exit:
  %r231 = call i64 @darwin_syscall(i64 1, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r231
s_kqueue:
  %r362 = call i64 @darwin_syscall(i64 362, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r362
s_kevent:
  %r363 = call i64 @darwin_syscall(i64 363, i64 %a, i64 %b, i64 %c, i64 %d, i64 %e, i64 %f)
  ret i64 %r363
s_ok:
  ret i64 0
bad:
  ret i64 -38
}

define internal i64 @caught(i64 %n, i64 %x) {
entry:
  %frame = alloca [256 x i8], align 16
  %base = load i64, ptr @base
  %slotnum = add i64 %base, 16
  %slot = inttoptr i64 %slotnum to ptr
  %prev = load i64, ptr %slot, align 8
  %oldtop = load i64, ptr @top, align 8
  %selfp = getelementptr i8, ptr %frame, i64 0
  %topp = getelementptr i8, ptr %frame, i64 8
  %env = getelementptr i8, ptr %frame, i64 16
  %prevp = getelementptr i8, ptr %frame, i64 232
  %frameint = ptrtoint ptr %frame to i64
  store i64 %frameint, ptr %selfp, align 8
  store i64 %oldtop, ptr %topp, align 8
  store i64 %prev, ptr %prevp, align 8
  store i64 %frameint, ptr %slot, align 8
  %again = call i32 @setjmp(ptr %env)
  %first = icmp eq i32 %again, 0
  br i1 %first, label %run, label %caught
run:
  %fn = call ptr @entry(i64 %n)
  %result = call i64 %fn(i64 %x, i64 0, i64 0, i64 0, i64 0, i64 0, i64 0, i64 0)
  store i64 %oldtop, ptr @top, align 8
  %prevp2 = getelementptr i8, ptr %frame, i64 232
  %prev2 = load i64, ptr %prevp2, align 8
  store i64 %prev2, ptr %slot, align 8
  ret i64 %result
caught:
  %valuep = getelementptr i8, ptr %frame, i64 248
  %value = load i64, ptr %valuep, align 8
  store i64 %oldtop, ptr @top, align 8
  %prevp3 = getelementptr i8, ptr %frame, i64 232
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
  %valuep = getelementptr i8, ptr %frame, i64 248
  store i64 %x, ptr %valuep, align 8
  %env = getelementptr i8, ptr %frame, i64 16
  call void @longjmp(ptr %env, i32 1)
  unreachable
}

")
