// What each row of a program (qc/core/rows.qc) means in C, and how a finished program begins when all its code is C. Read with what qc/kit/c.qc writes.
typedef unsigned long u64;
typedef long i64;
#define CC __attribute__((preserve_none))
#define NO_ALIAS_OF_VALUES restrict      // nobody else writes the stack of values while a function runs that doesn't ask where it is
#define PARAMETERS(R) u64 *R V, u64 p0, u64 p1, u64 p2, u64 p3, u64 p4, u64 p5, u64 p6, u64 p7
#define DECLARE(name) CC u64 name(PARAMETERS(NO_ALIAS_OF_VALUES));
#define FUNCTION(how) CC how u64 NAME(PARAMETERS(NO_ALIAS_OF_VALUES))     // benches/as_c.py says the NAME: F and its number
#define TOPS(how) CC how u64 NAME(PARAMETERS())
#define RARELY __attribute__((cold, noinline))
#define END }
typedef CC u64 code(PARAMETERS());
#define ADDRESS(x) ((u64)x)
#define X ({ u64 any; any; })
extern __attribute__((visibility("hidden"))) char T[];      // the table of functions, where the program's memory begins
static inline double as_float(u64 x) { return __builtin_bit_cast(double, x); }
static inline u64 as_word(double x) { return __builtin_bit_cast(u64, x); }
#define U(r) _Generic((r), double: as_word(r), default: (u64)(r))
#define F(r) _Generic((r), double: (double)(r), default: as_float(r))
#define SET(d, x) { __auto_type got = (x); r##d = _Generic((r##d), double: F(got), default: U(got)); }
#define BETWEEN(d, lo, hi) __builtin_assume((i64)U(r##d) >= (i64)lo##UL && (i64)U(r##d) <= (i64)hi##UL);
#define TWINS(a, b) __builtin_assume((U(r##a) | 1) == (U(r##b) | 1));
#define AT(type, a, n) (*(type *)((char *)U(r##a) + n))
#define IF(a, rare) if (__builtin_expect_with_probability(U(r##a) != 0, rare != 1, rare ? 0.999 : 0.5))

#define O0(d, v) SET(d, (u64)(v))
#define O1(d, a, b) SET(d, r##a)
#define O8(d, a, b) return U(r##a);
#define O13(d, n, b) SET(d, (u64)m##d)
#define ROOM(d, n) char m##d[n] __attribute__((aligned(8)));
#define O15(d, a, b) { __asm__ volatile("mov T+16(%%rip), %%rsp\n\tret" : : "a"(U(r##a)) : "memory"); __builtin_unreachable(); }
#define O16(d, a, n) SET(d, (u64)AT(unsigned char, a, n))
#define O17(d, a, n) SET(d, (u64)AT(unsigned short, a, n))
#define O18(d, a, n) SET(d, (u64)AT(unsigned, a, n))
#define O19(d, a, n) SET(d, AT(u64, a, n))
#define O39 O19
#define O20(d, a, n) AT(unsigned char, a, n) = U(r##d);
#define O21(d, a, n) AT(unsigned short, a, n) = U(r##d);
#define O22(d, a, n) AT(unsigned, a, n) = U(r##d);
#define O23(d, a, n) AT(u64, a, n) = U(r##d);
#define WORDS(d, a, op, b) SET(d, U(r##a) op U(r##b))
#define SIGNED(d, a, op, b) SET(d, (u64)((i64)U(r##a) op (i64)U(r##b)))
#define O24(d, a, b) WORDS(d, a, +, b)
#define O25(d, a, b) WORDS(d, a, -, b)
#define O26(d, a, b) WORDS(d, a, *, b)
#define O27(d, a, b) SIGNED(d, a, /, b)
#define O28(d, a, b) SIGNED(d, a, %, b)
#define O29(d, a, b) SET(d, (u64)((__int128)(i64)U(r##a) * (i64)U(r##b) >> 64))
#define O30(d, a, b) WORDS(d, a, &, b)
#define O31(d, a, b) WORDS(d, a, |, b)
#define O32(d, a, b) WORDS(d, a, ^, b)
#define O33(d, a, b) SET(d, U(r##a) << (U(r##b) & 63))
#define O34(d, a, b) SET(d, U(r##a) >> (U(r##b) & 63))
#define O35(d, a, b) SET(d, (u64)((i64)U(r##a) >> (U(r##b) & 63)))
#define O36(d, a, b) SET(d, (u64)(U(r##a) == U(r##b)))
#define O37(d, a, b) SIGNED(d, a, <, b)
#define O38(d, a, b) SET(d, (u64)(U(r##a) < U(r##b)))
#define FLOATS(d, a, op, b) SET(d, F(r##a) op F(r##b))
#define O40(d, a, b) FLOATS(d, a, +, b)
#define O41(d, a, b) FLOATS(d, a, -, b)
#define O42(d, a, b) FLOATS(d, a, *, b)
#define O43(d, a, b) FLOATS(d, a, /, b)
#define O44(d, a, b) SET(d, __builtin_sqrt(F(r##a)))
#define O45(d, a, b) SET(d, (u64)(F(r##a) == F(r##b)))
#define O46(d, a, b) SET(d, (u64)(F(r##a) < F(r##b)))
#define O47(d, a, b) SET(d, (u64)(F(r##a) <= F(r##b)))
#define O48(d, a, b) SET(d, (double)(i64)U(r##a))
#define O49(d, a, b) SET(d, (u64)__builtin_ia32_cvttsd2si64((__v2df){F(r##a), 0}))
#define O50(d, a, b) SET(d, __builtin_floor(F(r##a)))
#define VALS(d, n) SET(d, (u64)(V + n))
#define O52(d, a, b) { u64 many = U(r##a); SET(d, (u64)V) for (u64 k = 0; k < many; k++) V[k] = 0; V += many; }
#define O53(d, a, b) SET(d, (u64)T)
#define O54 O1
#define O56(d, a, b) V = (u64 *)U(r##a);
#define O59 O56
#define O60(d, a, b)
#define O61(d, a, b) SET(d, (u64)__builtin_ia32_tzcnt_u64(U(r##a)))

#define CALL(d, ...) SET(d, (__VA_ARGS__))
#define TAIL(...) __attribute__((musttail)) return __VA_ARGS__;
#define CODE(a) (*(code **)(T + (U(r##a) << 6) + 24))
typedef double __v2df __attribute__((vector_size(16)));

// `catch` leaves on the stack where to go on, the stack of values and the catch around it, as the machine code does (qc/print/x86.qc `catch-call`), and a throw
// goes there. Who calls keeps rbp. The stack of values behind it is the one that was left there: a new coroutine begins in a copy of that, with one of its own.
struct caught { u64 value, *values; };
CC struct caught catcher(u64 *V, u64 function, u64 argument);
#define CATCH(d, f, x, top) { struct caught got = catcher(V + top, U(r##f), U(r##x)); V = got.values - top; r##d = got.value; }

static inline u64 kernel(u64 n, u64 a, u64 b, u64 c, u64 d, u64 e, u64 f) {
    register u64 r10 __asm__("r10") = d, r8 __asm__("r8") = e, r9 __asm__("r9") = f;
    __asm__ volatile("syscall" : "+a"(n) : "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8), "r"(r9) : "rcx", "r11", "memory");
    return n;
}
// A handler of signals is a function of the program: it finds its arguments where one in C does, and the values of the innermost catch.
extern u64 handler;
void on_signal(void);
static inline u64 SYS(int none, u64 n, u64 a, u64 b, u64 c, u64 d, u64 e, u64 f, u64 no) {
    if (n == 13) { handler = *(u64 *)b; *(u64 *)b = (u64)on_signal; }
    return kernel(n, a, b, c, d, e, f);
}

// A program of several files has the rest in one of them, which says the IMAGE.
struct segment { u64 to, size, lies, bytes; };
struct record { u64 n; code *c; };
extern const struct record records[];
extern code *const first;
#ifdef IMAGE
extern const struct segment lies[];
__asm__(".globl catcher; catcher: push %rbp; push %rbp; push T+16(%rip); push %r12; lea 1f(%rip), %rax; push %rax; mov %rsp, T+16(%rip); lea T(%rip), %rax; shl $6, %r13;"
        "mov 24(%rax,%r13), %rax; mov %r14, %r13; call *%rax; add $8, %rsp; 1: pop %rdx; pop T+16(%rip); pop %rbp; pop %rbp; ret");
u64 handler;
__asm__(".globl on_signal; on_signal: mov T+16(%rip), %rax; mov 8(%rax), %r12; mov %rdi, %r13; mov %rsi, %r14; jmp *handler(%rip)");
// THE START. The image is laid in memory as the system would do it, then the records of the functions get the code from here.
void begun(u64 *sp) {
    const struct segment *s = lies;
    const struct record *r = records;
    u64 file = kernel(2, (u64)IMAGE, 0, 0, 0, 0, 0);
    for (; s->size; s++) {
        kernel(9, s->to, s->size, 3, 0x4032, -1, 0);
        if (s->bytes) kernel(9, s->to, s->bytes, 3, 0x12, file, s->lies);
        if (s->size > s->bytes) for (volatile char *p = (char *)s->to + s->bytes; (u64)p & 4095; p++) *p = 0;     // the rest of the file's last page
    }
    kernel(3, file, 0, 0, 0, 0, 0);
    for (; r->c; r++) *(code **)(T + (r->n << 6) + 24) = r->c;
    kernel(231, first((u64 *)(T + (3UL << 30)), (u64)sp, X, X, X, X, X, X, X), 0, 0, 0, 0, 0);
    __builtin_unreachable();
}
__asm__(".globl _start; _start: mov %rsp, %rdi; and $-16, %rsp; call begun");
#endif
