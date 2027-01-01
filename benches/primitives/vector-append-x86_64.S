        .text
        .globl run
        .type run, @function
run:
        pushq   %rbx
        pushq   %r12
        pushq   %r13
        pushq   %r14
        pushq   %r15
        movq    %rdi, %r15               # remaining rounds
        xorq    %r14, %r14               # total
.Lround:
        testq   %r15, %r15
        jle     .Ldone
        xorl    %ebx, %ebx               # vector pointer
        xorl    %r12d, %r12d             # length
        xorl    %r13d, %r13d             # capacity
.Lgrow:
        movq    %rbx, %rdi
        testq   %r13, %r13
        jne     .Ldouble
        movl    $4, %r13d
        jmp     .Lresize
.Ldouble:
        addq    %r13, %r13
.Lresize:
        leaq    (,%r13,8), %rsi
        call    realloc@PLT
        movq    %rax, %rbx
.Lbatch:
        movl    $1000, %r10d
        cmpq    %r10, %r13
        cmovbq  %r13, %r10
.Lstore:
        incq    %r12
        movq    %r12, -8(%rbx,%r12,8)
        cmpq    %r10, %r12
        jne     .Lstore
        cmpq    $1000, %r12
        jne     .Lgrow

        vpxor   %ymm0, %ymm0, %ymm0
        xorl    %ecx, %ecx
.Lsum:
        vpaddq  (%rbx,%rcx,8), %ymm0, %ymm0
        addl    $4, %ecx
        cmpl    $1000, %ecx
        jne     .Lsum
        vextracti128 $1, %ymm0, %xmm1
        vpaddq  %xmm1, %xmm0, %xmm0
        vpshufd $0x4e, %xmm0, %xmm1
        vpaddq  %xmm1, %xmm0, %xmm0
        movq    %xmm0, %rcx
        addq    %rcx, %r14
        vzeroupper
        movq    %rbx, %rdi
        call    free@PLT
        decq    %r15
        jmp     .Lround
.Ldone:
        cvtsi2sdq %r14, %xmm0
        popq    %r15
        popq    %r14
        popq    %r13
        popq    %r12
        popq    %rbx
        ret
        .size run, .-run
        .section .note.GNU-stack,"",@progbits
