;; ELF64 executable for AArch64 Linux with a fixed QC arena.
;; Shares arm64.qc's code-space layout and deferred open-row format with macho.qc.
(use "qx/shared.qc")
(use "qx/image-arm64.qc")
;; The file lies outside of the arena, which is mapped over what was there. Its code finds everything else by distance.
(def FILE-AT 0x10000000)
;; AArch64 PC-relative address helpers.
(def (enc-adr r off) (| 0x10000000 r (<< (& off 3) 29) (<< (& (>> off 2) 0x7ffff) 5)))
(def (enc-adrp r pages-off) (| 0x90000000 r (<< (& pages-off 3) 29) (<< (& (>> pages-off 2) 0x7ffff) 5)))
(def (elf-phdr p type flags off vaddr filesz memsz align)
  (store4 p 0 type) (store4 p 4 flags) (store8 p 8 off)
  (store8 p 16 vaddr) (store8 p 24 vaddr) (store8 p 32 filesz) (store8 p 40 memsz) (store8 p 48 align))
(closed (image name rooms main gap after state end)
  (store8 CODE-SIZE 0 0)
  (place-code)
  (let (at (table) entry 1024 header PAGE last (+ header (load8 CODE-SIZE 0)) data (pages last)
        rules (load8 RULES 0) open (and (not rules) (opens?)) memory (behind-table)
        source (if rules (packed gap after state end) memory)
        entries (own 0) used (image-table entries open) table-size (if open (load4 (fn 1) 16))
        first (& (+ (- (if rules (load8 at 48) gap) memory) 15) -16) rest (if table-size (& (+ (- end after) 15) -16) 0)
        bytes (+ used first rest) code (code-base) vbase FILE-AT
        from (if table-size data last)
        end (pages (+ from table-size bytes)) pad (- end from table-size bytes)
        lead (- (pages (+ used first)) used first) skip (if (and table-size (<= lead pad)) lead (& pad 15))
        entries-at (+ (- from header) skip)
        release (if table-size (& (+ skip used first) (- 0 PAGE)) (- end data))
        size (+ from pad 16) h (own size) start (+ h entry)
        d (- (+ h header) code))
    (clear-bytes h size)
    (put-code d)
    ;; ELF64 header: EM_AARCH64 (183), ET_EXEC (2), 2 PT_LOAD segments (RX text/code, RW data).
    (store8 h 0 0x00010102464c457f)
    (store2 h 16 2) (store2 h 18 183) (store4 h 20 1)
    (store8 h 24 (+ vbase entry)) (store8 h 32 64)
    (store2 h 52 64) (store2 h 54 56) (store2 h 56 2)
    (elf-phdr (+ h 64) 1 5 0 vbase data data PAGE)
    (elf-phdr (+ h 120) 1 6 data (+ vbase data) (- end data) (- end data) PAGE)
    ;; Linux passes argc/argv directly at sp. Map QC's arena via SYS_mmap (222) with MAP_PRIVATE|MAP_ANON|MAP_NORESERVE|MAP_FIXED (0x4032).
    (store4 start 0 0x910003e7)  ; mov x7, sp
    (store4 start 4 0xd503201f)  ; nop
    (store4 start 8 0x58000680)  ; ldr x0, 0xd8 <base>
    (store4 start 12 0x58000d21) ; ldr x1, mapped bytes
    (store4 start 16 0xd2800062) ; mov x2, #0x3 (PROT_READ|PROT_WRITE)
    (store4 start 20 0xd2880643) ; mov x3, #0x4032 (MAP_PRIVATE|MAP_ANON|MAP_NORESERVE|MAP_FIXED)
    (store4 start 24 0x92800004) ; mov x4, #-0x1
    (store4 start 28 0xd2800005) ; mov x5, #0x0
    (store4 start 32 0xd2801bc8) ; mov x8, #222 (SYS_mmap)
    (store4 start 36 0xd4000001) ; svc #0
    (store4 start 40 0x58000588) ; ldr x8, 0xd8 <base>
    (store4 start 44 0xeb08001f) ; cmp x0, x8
    (store4 start 48 0x540004e1) ; b.ne fail
    (store4 start 52 (enc-adr 9 (- header (+ entry 52)))) ; adr x9, code
    (store4 start 56 0xaa0803f5) ; mov x21, x8
    (store4 start 60 0x5800052a) ; ldr x10, 0xe0 <entries offset>
    (store4 start 64 0x8b0a012b) ; add x11, x9, x10
    (store4 start 68 0x1400000d) ; b 120
    (store4 start 96 0xd350fc01) ; lsr x1, x0, #16
    (store4 start 100 0x53003c00) ; uxth w0, w0
    (store4 start 104 0x8b00190c) ; add x12, x8, x0, lsl #6
    (store4 start 108 0x8b020122) ; add x2, x9, x2
    (store4 start 112 0xf9000d82) ; str x2, [x12, #24]
    (store4 start 116 0xf8026181) ; stur x1, [x12, #38]
    (store4 start 120 0xb9400962) ; ldr w2, [x11, #8]
    (store4 start 124 (| 0xf8400560 (<< ENTRY-BYTES 12))) ; ldr x0, [x11], #ENTRY-BYTES
    (store4 start 128 0xb5ffff00) ; cbnz x0, 96
    (store4 start 132 0x9150010c) ; add x12, x8, #0x400, lsl #12
    (store4 start 136 (if first 0x5800034d 0x14000005)) ; ldr x13, texts
    (copy-loop (+ start 140) first)
    (store4 start 156 0x5800096c) ; ldr x12, after
    (store4 start 160 (if table-size 0x1400004e release 0x1400001b 0x1400001f))
    (store4 start 164 0x92fffffb) ; mov x27, #0xffffffffffff
    (store4 start 168 0xd2a80000) ; mov x0, #0x40000000
    (store4 start 172 0x8b0002b6) ; add x22, x21, x0
    (store4 start 176 0xd2ffff34) ; mov x20, #0xfff9000000000000
    (store4 start 180 0x580001a4) ; ldr x4, stack base
    (store4 start 184 0xaa0403ef) ; mov x15, x4
    (store4 start 188 0x580001f0) ; ldr x16, main
    (store4 start 192 0x8b090210) ; add x16, x16, x9
    (store4 start 196 0xd63f0200) ; blr x16
    (store4 start 200 0x14000002) ; b exit
    (store4 start 204 0xd2800fa0) ; mov x0, #125
    (store4 start 208 0xd2800bc8) ; mov x8, #94 (SYS_exit_group)
    (store4 start 212 0xd4000001) ; svc #0
    (store8 start 216 at) (store8 start 224 entries-at)
    (store8 start 232 (+ at (<< 1 32) (- PAGE (>> PAGE 3))))
    (store8 start 240 first) (store8 start 248 (- (lies-at main) code))
    (store8 start 256 release)
    (store4 start 268 (enc-adrp 0 (/ data 4096))) ; adrp x0, first writable page (4 KiB units)
    (store4 start 272 0x58ffff81) ; ldr x1, #-16
    (store4 start 276 0xd2801ae8) ; mov x8, #215 (SYS_munmap)
    (store4 start 280 0xd4000001) ; svc #0
    (store4 start 284 0x100001ab) ; adr x11, records
    (store4 start 288 0xaa1503ec) ; mov x12, x21: x8 held a system call
    (store4 start 292 0xd2800b0d) ; mov x13, #88
    (store4 start 296 0xf8408560) ; ldr x0, [x11], #8
    (store4 start 300 0xf8008580) ; str x0, [x12], #8
    (store4 start 304 0xf10021ad) ; subs x13, x13, #8
    (store4 start 308 0x54ffffa1) ; b.ne 296
    (store4 start 312 0x915002b8) ; add x24, x21, #0x400000
    (store4 start 316 0xf9400eb3) ; ldr x19, [x21, #24]
    (store4 start 320 0xd1000677) ; sub x23, x19, #1
    (store4 start 324 0xd1000a7c) ; sub x28, x19, #2
    (store4 start 328 0x9140431d) ; add x29, x24, #0x10000
    (store4 start 332 0x14000025) ; b 480
    (store8 at 40 rooms)
    (if (not rules) (store8 at 8 (+ memory first)))
    (image-header (+ start 336))
    (store4 start 420 (+ entries-at used first))
    (store8 start 432 (+ (<< 5 30) PAGE))
    (store8 start 456 after)
    (store4 start 472 0xa905b2ab) ; stp x11, x12, [x21, #88]
    (store4 start 476 (if release 0x17ffffcc 0x17ffffd0))
    (store4 start 480 0x9e67027f) ; fmov d31, x19
    (store4 start 484 0x91402319) ; add x25, x24, #0x8000
    (store4 start 488 0x17ffffaf) ; b 164
    (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
    (out h (+ from skip)) (out entries used) (out source first) (out (fn FIRST-OWN) table-size) (out after rest) (out (+ h from) (+ (- pad skip) 16))))
