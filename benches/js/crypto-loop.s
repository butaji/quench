# The product loop of Crypto by hand (crypto-loop.md): am3(digits, x, sum digits, carry, n), System V. 27 instructions a digit.
.intel_syntax noprefix
.globl am3
am3: # rdi t, rsi x, rdx w, rcx c, r8 n
 push rbx
 push rbp
 mov r9,rsi
 and r9,0x3fff
 sar rsi,14
 lea rdi,[rdi+r8*8]
 lea rdx,[rdx+r8*8]
 neg r8
 movabs r11,-0x800000000000
1: mov eax,[rdi+r8*8]
 mov ebx,eax
 and eax,0x3fff
 shr ebx,14
 mov r10,rax
 imul r10,rsi
 mov rbp,rbx
 imul rbp,r9
 add r10,rbp
 imul rax,r9
 mov ebp,r10d
 and ebp,0x3fff
 shl ebp,14
 add rax,rbp
 add rax,[rdx+r8*8]
 add rax,rcx
 mov rcx,rax
 sar rcx,28
 shr r10,14
 add rcx,r10
 imul rbx,rsi
 lea rcx,[rcx+rbx+0x80000]
 and eax,0xfffffff
 add rax,r11
 mov [rdx+r8*8],rax
 inc r8
 jnz 1b
 mov rax,rcx
 pop rbp
 pop rbx
 ret
