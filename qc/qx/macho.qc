;; A position-independent Mach-O with a fixed QC arena. Only the entry and the machine
;; instructions are executable. Rows and the table remain writable.
(use "qx/shared.qc")
(def MACHO-PAGE 16384)
(def (pages n) (& (+ n (- MACHO-PAGE 1)) (- 0 MACHO-PAGE)))
(def (mach-segment p name addr size off bytes prot)
  (store4 p 0 0x19) (store4 p 4 72) (copy (+ p 8) (+ name 8) (load8 name 0))
  (store8 p 24 addr) (store8 p 32 size) (store8 p 40 off) (store8 p 48 bytes)
  (store4 p 56 prot) (store4 p 60 prot))
(def (mach-path p cmd size offset path)
  (store4 p 0 cmd) (store4 p 4 size) (store4 p 8 offset)
  (copy (+ p offset) (+ path 8) (load8 path 0)))
;; Here all functions are made, asked for or not.
(def (demand main make gap after start rules) (do (rec go (n FIRST-OWN) (if (< n (made)) (do (call make n) (go (+ n 1))))) (link)))
;; Copy x13 bytes from x11 to x12, advancing both. The size is a positive multiple of 16.
(def (copy-loop p)
  (store4 p 0 0xa8c10560)    ; ldp x0, x1, [x11], #16
  (store4 p 4 0xa8810580)    ; stp x0, x1, [x12], #16
  (store4 p 8 0xf10041ad)    ; subs x13, x13, #16
  (store4 p 12 0x54ffffa1))  ; b.ne -12
(def (image name rooms main gap after start end)
  (let (at (table) h (own MACHO-PAGE) start (+ h 1024) base (<< 1 32)
        count (- (made) FIRST-OWN) table-size (pages (* FN count)) memory (+ at TABLE)
        ;; As in ELF, the two ranges keep their addresses without storing the gap.
        first (pages (- gap memory)) rest (- (pages end) after)
        bytes (+ first rest) code (+ at 0x30000000)
        code-size (pages (load8 CODE-SIZE 0)) data (+ MACHO-PAGE code-size)
        end (+ data table-size bytes) dyld (+ h 320))
    (clear-bytes h MACHO-PAGE)
    (store4 h 0 0xfeedfacf) (store4 h 4 0x0100000c) (store4 h 12 2)
    (store4 h 16 11) (store4 h 20 576) (store4 h 24 0x200085)
    (mach-segment (+ h 32) "__PAGEZERO" 0 base 0 0 0)
    (mach-segment (+ h 104) "__TEXT" base data 0 data 5)
    (mach-segment (+ h 176) "__DATA" (+ base data) (- end data) data (- end data) 3)
    (mach-segment (+ h 248) "__LINKEDIT" (+ base end) MACHO-PAGE end 16 1)
    (store4 dyld 0 0x80000022) (store4 dyld 4 48)
    (store4 dyld 48 2) (store4 dyld 52 24) (store4 dyld 56 end) (store4 dyld 64 end)
    (store4 dyld 72 11) (store4 dyld 76 80)
    (mach-path (+ dyld 152) 14 32 12 "/usr/lib/dyld")
    (mach-path (+ dyld 184) 12 56 24 "/usr/lib/libSystem.B.dylib")
    (store4 dyld 240 0x80000028) (store4 dyld 244 24) (store8 dyld 248 1024)
    ;; LC_BUILD_VERSION. Target the macOS 15 ABI with deployment from macOS 11 on arm64.
    (store4 dyld 264 50) (store4 dyld 268 24) (store4 dyld 272 1)
    (store4 dyld 276 0xb0000) (store4 dyld 280 0xf0000)
    ;; dyld passes argc and argv. Map QC's writable arena at the address
    ;; chosen by qx. Only code pointers in the table need the image slide.
    (store4 start 0 0xd1002027)  ; sub	x7, x1, #0x8
    (store4 start 4 0xf90000e0)  ; str	x0, [x7]
    (store4 start 8 0x58000680)  ; ldr	x0, 0xd8 <base>
    (store4 start 12 0xd2c00021)  ; mov	x1, #0x100000000
    (store4 start 16 0xd2800062)  ; mov	x2, #0x3
    (store4 start 20 0xd2820043)  ; mov	x3, #0x1002
    (store4 start 24 0x92800004)  ; mov	x4, #-0x1
    (store4 start 28 0xd2800005)  ; mov	x5, #0x0
    (store4 start 32 0xd28018b0)  ; mov	x16, #0xc5
    (store4 start 36 0xd4001001)  ; svc	#0x80
    (store4 start 40 0x58000588)  ; ldr	x8, 0xd8 <base>
    (store4 start 44 0xeb08001f)  ; cmp	x0, x8
    (store4 start 48 0x540004e1)  ; b.ne	0xcc <fail>
    (store4 start 52 0x1001de69)  ; adr x9, code
    (store4 start 56 0xaa0803f5)  ; mov x21, x8
    (store4 start 60 (| 0xd2800017 (<< FIRST-OWN 5)))  ; mov x23, FIRST-OWN
    (store4 start 64 0x5800050a)  ; ldr	x10, 0xe0 <codesize>
    (store4 start 68 0x8b0a012b)  ; add	x11, x9, x10
    (store4 start 72 0x580007cc)  ; ldr x12, 0x140 <first function>
    (store4 start 76 0x580004ed)  ; ldr	x13, 0xe8 <tablesize>
    (copy-loop (+ start 80))
    (store4 start 96 0x9150010c)  ; add x12, x8, #0x400, lsl #12
    (store4 start 100 (if first 0x5800046d 0x14000005))  ; ldr x13, texts, or skip empty texts
    (copy-loop (+ start 104))
    ;; Record 1 names deferred rows. Otherwise restore the second range now.
    (store4 start 120 (if (and rest (not (load8 (fn 1) 8))) 0x1400004c 0xa905b10b))  ; b copy or stp x11, x12, [x8, #88]
    (store4 start 124 0x14000023)  ; b 0x108 <release>
    (store4 start 128 0xcb0a012a)  ; sub x10, x9, x10
    (store4 start 132 0x5800062b)  ; ldr x11, 0x148 <count>
    (store4 start 136 0x580005cc)  ; ldr x12, 0x140 <first function>
    (store4 start 140 0xf9400d80)  ; ldr	x0, [x12, #0x18]
    (store4 start 144 0x8b0a0000)  ; add	x0, x0, x10
    (store4 start 148 0xf9000d80)  ; str	x0, [x12, #0x18]
    (store4 start 152 0x9101018c)  ; add	x12, x12, #0x40
    (store4 start 156 0xf100056b)  ; subs x11, x11, #1
    (store4 start 160 0x54ffff68)  ; b.hi 0x8c <fn>
    (store4 start 164 0xf9400d13)  ; ldr x19, [x8, #24]
    (store4 start 168 0xd2a80000)  ; mov x0, #0x40000000
    (store4 start 172 0x8b000116)  ; add x22, x8, x0
    (store4 start 176 0xaa3303f4)  ; mvn x20, x19
    (store4 start 180 0x8b0006cf)  ; add x15, x22, x0, lsl #1
    (store4 start 184 0x8b0001e4)  ; add x4, x15, x0
    (store4 start 188 0x580001f0)  ; ldr	x16, 0xf8 <main>
    (store4 start 192 0x8b0a0210)  ; add	x16, x16, x10
    (store4 start 196 0xd63f0200)  ; blr	x16
    (store4 start 200 0x14000002)  ; b	0xd0 <exit>
    (store4 start 204 0xd2800fa0)  ; mov	x0, #0x7d
    (store4 start 208 0xd2800030)  ; mov	x16, #0x1
    (store4 start 212 0xd4001001)  ; svc	#0x80
    (store8 start 216 at) (store8 start 224 code-size) (store8 start 232 table-size)
    (store8 start 240 first) (store8 start 248 (image-entry main code))
    (store8 start 256 code)
    ;; The arena now owns the table and texts. Release their original whole pages.
    (store4 start 264 0x8b0a0120)  ; add x0, x9, x10
    (store4 start 268 0xcb000161)  ; sub x1, x11, x0
    (store4 start 272 0x9272c421)  ; and x1, x1, #-16384
    (store4 start 276 0xd2800930)  ; mov x16, #73 (munmap)
    (store4 start 280 0xd4001001)  ; svc #0x80
    (store4 start 284 0x58ffff2a)  ; ldr x10, 0x100 <code>
    ;; The two bookkeeping records precede a gap up to FIRST-OWN. Only their first 88 bytes
    ;; come from the image. The startup code above has already installed the open row pointers.
    (store4 start 288 0x1000018b)  ; adr x11, 0x150 <records>
    (store4 start 292 0xaa0803ec)  ; mov x12, x8
    (store4 start 296 0xd2800b0d)  ; mov x13, #88
    (store4 start 300 0xf8408560)  ; ldr x0, [x11], #8
    (store4 start 304 0xf8008580)  ; str x0, [x12], #8
    (store4 start 308 0xf10021ad)  ; subs x13, x13, #8
    (store4 start 312 0x54ffffa1)  ; b.ne 0x12c
    (store4 start 316 0x17ffffd1)  ; b 0x80
    (store8 start 320 (fn FIRST-OWN)) (store8 start 328 count)
    (store8 at 32 code-size)
    (store8 at 40 rooms)
    (copy8 (+ start 336) at 11)
    (store4 start 424 0x5800010c)  ; ldr x12, after
    (store4 start 428 0x5800012d)  ; ldr x13, rest
    (copy-loop (+ start 432))
    (store4 start 448 0x17ffffd2)  ; b 0x108 <release>
    (store8 start 456 after) (store8 start 464 rest)
    (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
    (out h MACHO-PAGE) (out code code-size) (out (image-table (fn FIRST-OWN) table-size code) table-size) (out memory first) (out after rest) (out (+ h 2048) 16)))

;; The running image's text may have slid. Rebase only its code pointers
;; in the output table. New functions already have their final addresses.
(room SHIPPED-COUNT 8)
(def (image-entry n code)
  (let (p (fn-code (fn n)))
    (if (< n (load8 SHIPPED-COUNT 0)) (+ code (- p (fn-code (fn FIRST-OWN)))) p)))
(def (image-table at size code)
  (if (not (load8 SHIPPED-COUNT 0)) at
    (let (t (own size))
      (copy8 t at (>> size 3))
      (rec go (i FIRST-OWN)
        (if (< i (load8 SHIPPED-COUNT 0))
          (do (store8 (+ t (* FN (- i FIRST-OWN))) 24 (image-entry i code)) (go (+ i 1)))))
      t)))
