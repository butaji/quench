(use "qx/reach.qc")
(def HOLED 0)
(def CAN-KEEP 0)   ; qx/keep.qc
(def (program-kept path) 0) (def (outside-too from to rights) 0)
(def (record-in shared n) shared)
;; Spend at most one byte per 64 block bytes on avoiding split runs.
(def (room-in-file bytes bad)
  (if bad
    (let (end (code-space 0) pad (- (whole-loops bad end) end))
      (if (<= (<< pad 6) bytes) (code-space pad))))
  (code-space bytes))
(def (other-segment) 0)
(def (holes-left) 0)
(def (holes-near) 0)
(def (start-placed) 0)
;; Where the copy made at launch stands: in the last page of the code where that saves a page of the file. Rows stay in the writable pages.
(def (launch-at last data rows bytes copied)
  (if (or (<= (+ data rows bytes) (pages (+ last rows bytes))) (and rows (< (+ last copied) data))) data last))
(def (b-rel from to) (| 0x14000000 (& (>> (- to from) 2) 0x3ffffff)))
(def (cbz-rel r from to) (| 0xb4000000 r (<< (& (>> (- to from) 2) 0x7ffff) 5)))
(def (ldr-rel r from to) (| 0x58000000 r (<< (& (>> (- to from) 2) 0x7ffff) 5)))
(def (launch-data start n table-size release)
  (store4 start 8 (if (load8 TWO 0) (b-rel 8 492) 0x58000680))  ; ldr x0, 0xd8 <base> (or pre-mmap phase 1)
  (store4 start 12 0x58000d21) ; ldr x1, mapped bytes
  (store4 start 16 0xd2800062) ; mov x2, #0x3 (PROT_READ|PROT_WRITE)
  (store4 start 24 0x92800004) ; mov x4, #-0x1
  (store4 start 28 0xd2800005) ; mov x5, #0x0
  (store4 start 40 0x58000588) ; ldr x8, 0xd8 <base>
  (store4 start 44 0xeb08001f) ; cmp x0, x8
  (store4 start 48 0x540004e1) ; b.ne fail
  (store4 start 56 0xaa0803f5)  ; mov x21, x8
  (store4 start 60 0x5800052a)  ; ldr x10, 0xe0 <entries offset>
  (store4 start 64 0x8b0a012b)  ; add x11, x9, x10
  ;; Load the next entry at the tail. A zero record ends the table and leaves x11 at the texts.
  (store4 start 68 0x1400000d)  ; b 120
  (store4 start 96 0xd350fc01)  ; lsr x1, x0, #16
  (store4 start 100 0x53003c00)  ; uxth w0, w0
  (store4 start 104 0x8b00190c)  ; add x12, x8, x0, lsl #6
  (store4 start 108 0x8b020122)  ; add x2, x9, x2
  (store4 start 112 0xf9000d82)  ; str x2, [x12, #24]
  (store4 start 116 0xf8026181)  ; stur x1, [x12, #38]
  (store4 start 120 0xb9400962)  ; ldr w2, [x11, #8]
  (store4 start 124 (| 0xf8400560 (<< ENTRY-BYTES 12)))  ; ldr x0, [x11], #ENTRY-BYTES
  (store4 start 128 0xb5ffff00)  ; cbnz x0, 96
  ;; QX knows the exact multiple of 16. Peel the remainder in the space skipped by the entry walk.
  (store4 start 132 (ldr-rel 12 132 440))          ; ldr x12, behind-table
  (let (tail (& n 48))
    (store4 start 136 (if tail 0x17fffff0 n 0x5800034d 0x14000005)) ; b 72, ldr x13, or b 156
    (if tail
      (let (load (case tail 16 0x4cdf7160 32 0x4cdfa160 0x4cdf6160))
        (store4 start 72 load)                       ; ld1 one to three vectors, [x11], tail
        (store4 start 76 (^ load 0x4000e0))          ; st1 same vectors, [x12], tail
        (store4 start 80 0x5800050d)                 ; ldr x13, bulk bytes
        (store4 start 84 (if (>= n 64) 0x1400000e 0x14000012))))) ; b 140 or b 156
  (store8 start 240 (& n -64))
  (store4 start 140 0x4cdf2160)                      ; ld1 {v0-v3}, [x11],64
  (store4 start 144 0x4c9f2180)                      ; st1 {v0-v3}, [x12],64
  (store4 start 148 0xf10101ad)                      ; subs x13,x13,64
  (store4 start 152 0x54ffffa1)                     ; b.ne 140
  (store4 start 156 0x5800096c)  ; ldr x12, after
  (store4 start 160 (if table-size 0x1400004e release 0x1400001b 0x1400001f))  ; defer or release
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
  (store4 start 272 0x58ffff81) ; ldr x1, #-16
  ;; Copy exactly 88 bytes. The deferred row pointers at 88 and 96 are already installed.
  (store4 start 284 0x100001ab) ; adr x11, records
  (store4 start 288 0x4cdf2160) ; ld1 {v0-v3}, [x11],64
  (store4 start 292 0x3dc00164) ; ldr q4, [x11]
  (store4 start 296 0xfd400965) ; ldr d5, [x11,#16]
  (store4 start 300 0x4c0022a0) ; st1 {v0-v3}, [x21]
  (store4 start 304 0x3d8012a4) ; str q4, [x21,#64]
  (store4 start 308 0xfd002aa5) ; str d5, [x21,#80]
  (store4 start 312 (ldr-rel 24 312 440)) ; ldr x24, behind-table
  (store4 start 316 0x58000173) ; ldr x19, records + 24
  (store4 start 320 0xd1000677) ; sub x23, x19, #1
  (store4 start 324 0xd1000a7c) ; sub x28, x19, #2
  (store4 start 328 0x9140431d) ; add x29, x24, #0x10000
  (store4 start 332 0x14000025) ; b 480
  (store4 start 472 0xa905b2ab) ; stp x11, x12, [x21, #88]
  (store4 start 476 (if release 0x17ffffcc 0x17ffffd0))
  (store4 start 480 0x4e080e7f) ; dup v31.2d, x19
  (store4 start 484 0x91402319) ; add x25, x24, #0x8000
  (store4 start 488 0x17ffffaf) ; b 164
  (if (load8 TWO 0)
    (do (store4 start 496 0xa9bf27e7)                 ; stp x7, x9, [sp, #-16]!
        (store4 start 500 0xa9bf7fff)                 ; stp xzr, xzr, [sp, #-16]!
        (store4 start 504 0x910003f5)                 ; mov x21, sp ([x21] == 0)
        (store4 start 508 0x910003e4)                 ; mov x4, sp
        (store4 start 512 0xd10103ff)                 ; sub sp, sp, #64
        (store4 start 516 (ldr-rel 16 516 248))       ; ldr x16, main
        (store4 start 520 0x8b090210)                 ; add x16, x16, x9
        (store4 start 524 0xd63f0200)                 ; blr x16
        (store4 start 528 (cbz-rel 0 528 208))        ; cbz x0, exit
        (store4 start 532 0x910143ff)                 ; add sp, sp, #80
        (store4 start 536 0xa8c127e7)                 ; ldp x7, x9, [sp], #16
        (store4 start 540 (ldr-rel 0 540 216))        ; ldr x0, base
        (store4 start 544 (b-rel 544 12)))))          ; b 12 (mmap)
;; Texts and fixed objects precede the live heap. Leave offset zero for the unreached mark.
(def (packed gap after state end)
  (let (at (behind-table) texts (items-placed at (texts-end gap) text-bytes (+ at 8))
        live (items-placed after state object-bytes texts) limit (items-placed state end object-bytes live)
        bytes (- limit at) data (own (& (+ bytes 15) -16)))
    (store8 data 0 0)
    (if (& bytes 8) (store8 (+ data bytes) 0 0))
    (put-items gap after end (- data at))
    (store8 (fn 0) 48 limit) (store8 (fn 0) 56 live) (store8 (fn 0) 8 limit)
    data))
;; Two halfwords for number and arity, one word for notes and one for the offset. Code space is bounded at 2^28 bytes.
(def ENTRY-BYTES 12)
;; Only visit marked functions. In an open image blocks-kept retains every entry as a record.
(def (next-record n end)
  (rec go (i n)
    (if (or (= i end) (load1 (+ RECORD-USE i) 0)) i
      (go (+ i (if (and (<= (+ i 8) end) (= (load8 (+ RECORD-USE i) 0) 0)) 8 1))))))
;; Include the final offset and padding to an 8-byte boundary.
(room CHUNK-OFFS (* 4 (+ OPEN-CHUNKS 2)))
(room ENTRY-P 8)
(closed (pack-fn-record dest f loc base)
  (if (from-qx? f)
    (do (store4 dest 0 (- (ahead-words f) base)) (store4 dest 4 (- (fn-facts f) base)) (store4 dest 8 0) (store4 dest 12 loc)
        (copy8 (+ dest 16) (+ f 32) 4) (+ dest 48))
    (let (wide (and (= (fn-lo f) LOWEST) (= (fn-hi f) HIGHEST)) cw (fn-constants f) has-w (!= cw 0) base-sz (- 32 (<< wide 4)))
      (store4 dest 0 (| 1 (<< loc 1) (<< has-w 29) (<< wide 30)))
      (store4 dest 4 (load4 f 36))
      (copy8 (+ dest 8) (+ f 40) (- 3 (<< wide 1)))
      (if has-w (store8 (+ dest base-sz) 0 cw))
      (+ dest base-sz (<< has-w 3)))))
(closed (finish-open-dir chunks dest)
  (let (dir-off (- dest (fn FIRST-OWN)) dir-bytes (<< (+ chunks 1) 2)
        tail (+ dest (& (+ dir-bytes 7) -8)))
    (store4 CHUNK-OFFS (<< chunks 2) dir-off)
    (copy8 dest CHUNK-OFFS (>> (& (+ dir-bytes 7) -8) 3))
    (store4 tail 0 chunks) (store4 tail 4 dir-off)
    (store4 (fn 1) 16 (- (+ tail 8) (fn FIRST-OWN)))))
(closed (pack-chunk lo hi dest open base)
  (rec go (from lo dest dest)
    (let (n (next-record from hi))
      (if (= n hi) dest
        (let (f (fn n) at (lies-at n) offset (- at (code-base)) early (and at (entry-needed n) (or (not open) (not (load8 STEPS-NEXT 8)) (< n (load8 STEPS-NEXT 8))))
              p (load8 ENTRY-P 0))
          (if early (do (store2 p 0 n) (store2 p 2 (fn-params f)) (store4 p 4 (fn-notes f)) (store4 p 8 offset) (store8 ENTRY-P 0 (+ p ENTRY-BYTES))))
          (if (not open) (go (+ n 1) dest)
            (let (dest (if (!= from n) (do (store8 dest 0 (* (- from n) 2)) (+ dest 8)) dest)
                  loc (if (and at (not early)) (+ offset 1) 0))
              (go (+ n 1) (pack-fn-record dest f loc base)))))))))
;; Only a function used as a value needs its entry at startup. Direct calls are linked.
;; Open records are packed in 2^OPEN-CHUNK-SHIFT groups with a 4-byte offset directory so startup
;; only unpacks the chunks that mix or the linker actually reads.
(closed (image-table entries open base)
  (store8 ENTRY-P 0 entries)
  (rec chunk (c 0 dest (fn FIRST-OWN))
    (let (lo (+ FIRST-OWN (<< c OPEN-CHUNK-SHIFT)) hi (min (made) (+ lo (<< 1 OPEN-CHUNK-SHIFT))))
      (if (>= lo (made))
        (let (p (load8 ENTRY-P 0))
          (if open (finish-open-dir c dest))
          (store8 p 0 0) (store4 p 8 0) (let (bytes (+ (- p entries) ENTRY-BYTES)) (own bytes) bytes))
        (do (if open (store4 CHUNK-OFFS (<< c 2) (- dest (fn FIRST-OWN))))
            (chunk (+ c 1) (pack-chunk lo hi dest open base)))))))
;; The file: header, entry, code, and the writable pages with what the start takes from them. How a system names these parts and is asked for memory it says
;; itself: CODE-LIES, file-begun and the words of its calls. Every other address is found by distance from the code.
(def (distance word r off) (| word r (<< (& off 3) 29) (<< (& (>> off 2) 0x7ffff) 5)))
(closed (image name rooms main gap after state end)
  (store8 CODE-SIZE 0 0)
  (place-code)
  ;; Only the writable segment needs a page boundary.
  (let (at (table) entry 1024 header CODE-LIES last (+ header (load8 CODE-SIZE 0)) data (pages last)
        rules (load8 RULES 0) open (and (not rules) (opens?)) memory (behind-table)
        source (if rules (packed gap after state end) memory)
        entries (own 0) used (image-table entries open after) table-size (if open (load4 (fn 1) 16))
        first (& (+ (- (if rules (load8 at 48) gap) memory) 15) -16) rest (if table-size (& (+ (- end after) 15) -16) 0)
        bytes (+ used first rest) code (code-base)
        from (launch-at last data table-size bytes (+ used first)) end (pages (+ from table-size bytes)) pad (- end from table-size bytes)
        ;; Keep the mapped rows aligned. Spend spare padding up front if it lets us release a whole page.
        rows (+ from used first) lead (- (pages rows) rows) skip (if (and table-size (<= lead pad)) lead (& pad 15))
        entries-at (+ (- from header) skip)
        release (if table-size (- (& (+ skip rows) (- 0 PAGE)) data) (- end data))
        size (+ from pad 16) h (own size) start (+ h entry))
    (clear-bytes h size)
    (put-code (- (+ h header) code))
    (file-begun h entry data end)
    ;; argc and argv come as the system gives them. QC's writable arena is mapped at the address chosen by qx.
    (store4 start 0 ARGUMENTS-AT) (store4 start 4 ARGUMENTS-KEPT)
    (store4 start 20 MAP-FLAGS) (store4 start 32 CALL-MAP) (store4 start 36 CALL-SYSTEM)
    (store4 start 52 (distance 0x10000000 9 (- header (+ entry 52))))  ; adr x9, code
    (launch-data start first table-size release)
    (if (load8 TWO 0) (store4 start 492 (distance 0x10000000 9 (- header (+ entry 492)))))  ; adr x9, code
    (store4 start 208 CALL-EXIT) (store4 start 212 CALL-SYSTEM)
    (store8 start 216 at) (store8 start 224 entries-at)
    ;; Share a page between the downward QC stack and upward values. Leave each its full GiB.
    (store8 start 232 (+ at (<< 1 32) (- PAGE (>> PAGE 3))))
    (store8 start 248 (- (lies-at main) code))
    ;; Keep the page containing the first deferred record. Closed images can release all the data pages.
    (store8 start 256 release)
    (store4 start 268 (distance 0x90000000 0 (/ data 4096)))  ; adrp x0, first writable page
    (store4 start 276 CALL-UNMAP) (store4 start 280 CALL-SYSTEM)
    (store8 at 40 rooms)
    ;; Deferred rows stay in the file. Allocate after the last word copied at startup.
    (if (not rules) (store8 at 8 (+ memory first)))
    (image-header (+ start 336))
    ;; Byte distances from the deferred records to their rows and back to the code.
    (store4 start 420 (+ entries-at used first))
    (store8 start 432 (+ (<< 5 30) PAGE))
    (store8 start 440 memory)
    (store8 start 456 after)
    (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
    (out h (+ from skip)) (out entries used) (out source first) (out (fn FIRST-OWN) table-size) (out after rest) (out (+ h from) (+ (- pad skip) 16))
    (if (and open (load8 IR-OUT 0))
      (let (nlen (load8 name 0) ir-name (own (+ nlen 12)))
        (copy (+ ir-name 8) (+ name 8) nlen)
        (store1 (+ ir-name 8 nlen) 0 '.')
        (store1 (+ ir-name 8 nlen) 1 'i')
        (store1 (+ ir-name 8 nlen) 2 'r')
        (store1 (+ ir-name 8 nlen) 3 0)
        (store8 ir-name 0 (+ nlen 3))
        (let (saved-fd (load8 FD 0) ifd (sys 2 (+ ir-name 8) 577 0x1a4))
          (if (< ifd 0) (wrong "cannot write LLVM archive\n"))
          (store8 FD 0 ifd)
          (out (load8 IR-OUT 0) (ir-size))
          (sys 3 ifd)
          (store8 FD 0 saved-fd))))))
