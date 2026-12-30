;; A position-independent Mach-O with a fixed QC arena. Only the entry and the machine
;; instructions are executable. Rows and the table remain writable.
(use "qx/shared.qc")
(def (mach-segment p name addr size off bytes prot)
  (store4 p 0 0x19) (store4 p 4 72) (copy (+ p 8) (+ name 8) (load8 name 0))
  (store8 p 24 addr) (store8 p 32 size) (store8 p 40 off) (store8 p 48 bytes)
  (store4 p 56 prot) (store4 p 60 prot))
(def (mach-path p cmd size offset path)
  (store4 p 0 cmd) (store4 p 4 size) (store4 p 8 offset)
  (copy (+ p offset) (+ path 8) (load8 path 0)))
(use "qx/reach.qc")
(def (room-in-file bytes bad) (code-space bytes))
(def (other-segment) 0)
;; Copy x13 bytes from x11 to x12, advancing both. The size is a positive multiple of 16.
(def (copy-loop p)
  (store4 p 0 0xa8c10560)    ; ldp x0, x1, [x11], #16
  (store4 p 4 0xa8810580)    ; stp x0, x1, [x12], #16
  (store4 p 8 0xf10041ad)    ; subs x13, x13, #16
  (store4 p 12 0x54ffffa1))  ; b.ne -12
;; Texts and fixed objects precede the live heap. Leave offset zero for the unreached mark.
(def (packed gap after state end)
  (let (at (behind-table) texts (each-item at gap text-bytes place-item (+ at 8))
        live (each-item after state object-bytes place-item texts) limit (each-item state end object-bytes place-item live)
        bytes (- limit at) data (own (& (+ bytes 15) -16)))
    (store8 data 0 0)
    (if (& bytes 8) (store8 (+ data bytes) 0 0))
    (put-items gap after end (- data at))
    (store8 (fn 0) 48 limit) (store8 (fn 0) 56 live) (store8 (fn 0) 8 limit)
    data))
;; Two halfwords for number and arity, one word for notes and one for the offset. Code space is bounded at 2^28 bytes.
(def ENTRY-BYTES 12)
(closed (image name rooms main gap after state end)
  (store8 CODE-SIZE 0 0)
  (place-code)
  ;; Code follows the entry in the same page. Only the writable segment needs a page boundary.
  (let (at (table) entry 1024 header (+ entry 512) last (+ header (load8 CODE-SIZE 0)) data (pages last)
        rules (load8 RULES 0) open (and (not rules) (opens?)) memory (behind-table)
        source (if rules (packed gap after state end) memory)
        entries (own 0) used (image-table entries open) table-size (if open (load4 (fn 1) 16))
        first (& (+ (- (if rules (load8 at 48) gap) memory) 15) -16) rest (if table-size (& (+ (- end after) 15) -16) 0)
        bytes (+ used first rest) code (code-base)
        ;; Copy-only bytes can start immediately after code. Deferred tables need a writable mapping.
        from (if table-size data last) code-size (- from header)
        end (pages (+ from table-size bytes)) pad (- end from table-size bytes)
        ;; Keep the mapped rows aligned. Spend spare padding up front if it lets us release a whole page.
        lead (- (pages (+ used first)) used first) skip (if (and table-size (<= lead pad)) lead (& pad 15))
        release (if table-size (& (+ skip used first) (- 0 PAGE)) (- end data))
        size (+ from pad 16) h (own size) start (+ h entry) base (<< 1 32) dyld (+ h 320)
        d (- (+ h header) code))
    ;; place-code packs whole words. Only the header and padding need zeros.
    (clear-bytes h header) (clear-bytes (+ h last) (- size last))
    (put-code d)
    (store4 h 0 0xfeedfacf) (store4 h 4 0x0100000c) (store4 h 12 2)
    (store4 h 16 7) (store4 h 20 368) (store4 h 24 0x200085)
    (mach-segment (+ h 32) "__PAGEZERO" 0 base 0 0 0)
    (mach-segment (+ h 104) "__TEXT" base data 0 data 5)
    (mach-segment (+ h 176) "__DATA" (+ base data) (- end data) data (- end data) 3)
    (mach-segment (+ h 248) "__LINKEDIT" (+ base end) PAGE end 16 1)
    ;; Only the dynamic linker is needed: the program makes its own system calls.
    (mach-path dyld 14 32 12 "/usr/lib/dyld")
    (store4 dyld 32 0x80000028) (store4 dyld 36 24) (store8 dyld 40 entry)
    ;; LC_BUILD_VERSION. Target the macOS 15 ABI with deployment from macOS 11 on arm64.
    (store4 dyld 56 50) (store4 dyld 60 24) (store4 dyld 64 1)
    (store4 dyld 68 0xb0000) (store4 dyld 72 0xf0000)
    ;; dyld passes argc and argv. Map QC's writable arena at the address
    ;; chosen by qx. Only code pointers in the table need the image slide.
    (store4 start 0 0xd1002027)  ; sub	x7, x1, #0x8
    (store4 start 4 0xf90000e0)  ; str	x0, [x7]
    (store4 start 8 0x58000680)  ; ldr	x0, 0xd8 <base>
    (store4 start 12 0x58000d21)  ; ldr x1, mapped bytes
    (store4 start 16 0xd2800062)  ; mov	x2, #0x3
    (store4 start 20 0xd2820043)  ; mov	x3, #0x1002
    (store4 start 24 0x92800004)  ; mov	x4, #-0x1
    (store4 start 28 0xd2800005)  ; mov	x5, #0x0
    (store4 start 32 0xd28018b0)  ; mov	x16, #0xc5
    (store4 start 36 0xd4001001)  ; svc	#0x80
    (store4 start 40 0x58000588)  ; ldr	x8, 0xd8 <base>
    (store4 start 44 0xeb08001f)  ; cmp	x0, x8
    (store4 start 48 0x540004e1)  ; b.ne	0xcc <fail>
    (store4 start 52 (| 0x10000009 (<< (- header (+ entry 52)) 3)))  ; adr x9, code
    (store4 start 56 0xaa0803f5)  ; mov x21, x8
    (store4 start 60 0x5800052a)  ; ldr	x10, 0xe0 <codesize>
    (store4 start 64 0x8b0a012b)  ; add	x11, x9, x10
    ;; Each relocation carries the arity and flags needed before mix opens the rows.
    (store4 start 68 (| 0x9140016b (<< (>> skip 12) 10)))  ; add x11, x11, #high, lsl #12
    (store4 start 72 (| 0x9100016b (<< (& skip 4095) 10)))  ; add x11, x11, #low
    (store4 start 76 0x14000004)  ; b 92
    (store4 start 92 0xb9400962)  ; ldr w2, [x11, #8]
    (store4 start 96 (| 0xf8400560 (<< ENTRY-BYTES 12)))  ; ldr x0, [x11], #ENTRY-BYTES
    (store4 start 100 0xb4000100)  ; cbz x0, texts
    (store4 start 104 0xd350fc01)  ; lsr x1, x0, #16
    (store4 start 108 0x53003c00)  ; uxth w0, w0
    (store4 start 112 0x8b00190c)  ; add x12, x8, x0, lsl #6
    (store4 start 116 0x8b020122)  ; add x2, x9, x2
    (store4 start 120 0xf9000d82)  ; str x2, [x12, #24]
    (store4 start 124 0xf8026181)  ; stur x1, [x12, #38]
    (store4 start 128 0x17fffff7)  ; b 92
    (store4 start 132 0x9150010c)  ; add x12, x8, #0x400, lsl #12
    (store4 start 136 (if first 0x5800034d 0x14000005))  ; ldr x13, texts, or skip empty texts
    (copy-loop (+ start 140))
    (store4 start 156 0x5800096c)  ; ldr x12, after
    (store4 start 160 (if table-size 0x1400004e release 0x1400001b 0x1400001f))  ; b defer or release
    (store4 start 164 0x92fffffb)  ; mov x27, #0xffffffffffff
    (store4 start 168 0xd2a80000)  ; mov x0, #0x40000000
    (store4 start 172 0x8b000116)  ; add x22, x8, x0
    (store4 start 176 0xd2ffff34)  ; mov x20, #0xfff9000000000000
    (store4 start 180 0x580001a4)  ; ldr x4, stack base
    (store4 start 184 0xaa0403ef)  ; mov x15, x4
    (store4 start 188 0x580001f0)  ; ldr	x16, 0xf8 <main>
    (store4 start 192 0x8b090210)  ; add	x16, x16, x9
    (store4 start 196 0xd63f0200)  ; blr	x16
    (store4 start 200 0x14000002)  ; b	0xd0 <exit>
    (store4 start 204 0xd2800fa0)  ; mov	x0, #0x7d
    (store4 start 208 0xd2800030)  ; mov	x16, #0x1
    (store4 start 212 0xd4001001)  ; svc	#0x80
    (store8 start 216 at) (store8 start 224 code-size)
    ;; Share a page between the downward QC stack and upward values. Leave each its full GiB.
    (store8 start 232 (+ at (<< 1 32) (- PAGE (>> PAGE 3))))
    (store8 start 240 first) (store8 start 248 (- (lies-at main) code))
    ;; Keep the page containing the first deferred record. Closed images can release all the data pages.
    (store8 start 256 release)
    (store4 start 268 (| 0x90000000 (<< (/ data PAGE) 5)))  ; adrp x0, first writable page (four 4 KiB units per page)
    (store4 start 272 0x58ffff81)  ; ldr x1, #-16
    (store4 start 276 0xd2800930)  ; mov x16, #73 (munmap)
    (store4 start 280 0xd4001001)  ; svc #0x80
    ;; The two bookkeeping records precede a gap up to FIRST-OWN. Only their first 88 bytes
    ;; come from the image. The startup code above has already installed the open row pointers.
    (store4 start 284 0x100001ab)  ; adr x11, 0x150 <records>
    (store4 start 288 0xaa0803ec)  ; mov x12, x8
    (store4 start 292 0xd2800b0d)  ; mov x13, #88
    (store4 start 296 0xf8408560)  ; ldr x0, [x11], #8
    (store4 start 300 0xf8008580)  ; str x0, [x12], #8
    (store4 start 304 0xf10021ad)  ; subs x13, x13, #8
    (store4 start 308 0x54ffffa1)  ; b.ne 0x128
    (store4 start 312 0x91500118)  ; add x24, x8, #0x400000 (behind table)
    (store4 start 316 0xf9400d13)  ; ldr x19, [x8, #24]
    (store4 start 320 0xd1000677)  ; sub x23, x19, #1 (false)
    (store4 start 324 0xd1000a7c)  ; sub x28, x19, #2 (true)
    (store4 start 328 0x9140431d)  ; add x29, x24, #0x10000 (int zero)
    (store4 start 332 0x14000025)  ; b 480
    (store8 at 40 rooms)
    ;; Deferred rows stay in the file. Allocate after the last word copied at startup.
    (if (not rules) (store8 at 8 (+ memory first)))
    (image-header (+ start 336))
    ;; Byte distances from the deferred records to their rows and back to the code.
    (store4 start 420 (+ code-size skip used first))
    (store8 start 432 (+ (<< 5 30) PAGE))
    (store8 start 456 after)
    (store4 start 472 0xa905b10b)  ; stp x11, x12, [x8, #88]
    (store4 start 476 (if release 0x17ffffcc 0x17ffffd0))  ; b release or records
    (store4 start 480 0x9e67027f)  ; fmov d31, x19 (AT-HAND in float bank)
    (store4 start 484 0x14000001)  ; b 488
    (store4 start 488 0x91402319)  ; add x25, x24, #0x8000
    (store4 start 492 0x17ffffae)  ; b 164
    (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
    (out h (+ from skip)) (out entries used) (out source first) (out (fn FIRST-OWN) table-size) (out after rest) (out (+ h from) (+ (- pad skip) 16))))

;; Only a function used as a value needs its entry at startup. Direct calls are linked.
;; Open records keep the other code offsets plus one until mix asks for the rows.
(closed (image-table entries open)
  (rec go (n FIRST-OWN p entries dest (fn FIRST-OWN) skipped 0)
    (if (= n (made))
      (do (if open (store4 (fn 1) 16 (- dest (fn FIRST-OWN))))
          (store8 p 0 0) (store4 p 8 0) (let (bytes (+ (- p entries) ENTRY-BYTES)) (own bytes) bytes))
      (let (f (fn n) at (lies-at n) offset (- at (code-base)) early (and at (entry-needed n)))
        (if early (do (store2 p 0 n) (store2 p 2 (fn-params f)) (store4 p 4 (fn-notes f)) (store4 p 8 offset)))
        (let (p (if early (+ p ENTRY-BYTES) p))
          (if (not open) (go (+ n 1) p dest 0)
              (not (record-needed n)) (go (+ n 1) p dest (+ skipped 1))
            ;; Slide records down in place. Closed functions have no rows or row count.
            (let (dest (if skipped (do (store8 dest 0 (- 0 (* skipped 2))) (+ dest 8)) dest)
                  loc (if (and at (not early)) (+ offset 1) 0))
              (if (fn-rows f)
                (do (store8 f 24 loc) (copy8 dest f 8) (go (+ n 1) p (+ dest FN) 0))
                (let (wide (and (= (fn-lo f) LOWEST) (= (fn-hi f) HIGHEST)))
                  (store4 dest 0 (| 1 (<< loc 1) (if wide UNBOUNDED 0)))
                  (store4 dest 4 (load4 f 36))
                  (copy8 (+ dest 8) (+ f 40) (if wide 1 3))
                  (go (+ n 1) p (+ dest (if wide 16 32)) 0))))))))))
