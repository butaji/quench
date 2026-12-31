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
(use "qx/image-arm64.qc")
(closed (image name rooms main gap after state end)
  (store8 CODE-SIZE 0 0)
  (place-code)
  ;; Code follows the entry in the same page. Only the writable segment needs a page boundary.
  (let (at (table) entry 1024 header (+ entry 512) last (+ header (load8 CODE-SIZE 0)) data (pages last)
        rules (load8 RULES 0) open (and (not rules) (opens?)) memory (behind-table)
        source (if rules (packed gap after state end) memory)
        entries (own 0) used (image-table entries open after) table-size (if open (load4 (fn 1) 16))
        first (& (+ (- (if rules (load8 at 48) gap) memory) 15) -16) rest (if table-size (& (+ (- end after) 15) -16) 0)
        bytes (+ used first rest) code (code-base)
        ;; Keep the launch copy off the last code page unless sharing saves a file page.
        end (pages (+ (if table-size data last) table-size bytes))
        from (if (<= (+ data bytes) end) data last) pad (- end from table-size bytes)
        ;; Keep the mapped rows aligned. Spend spare padding up front if it lets us release a whole page.
        lead (- (pages (+ used first)) used first) skip (if (and table-size (<= lead pad)) lead (& pad 15))
        entries-at (+ (- from header) skip)
        release (if table-size (& (+ skip used first) (- 0 PAGE)) (- end data))
        size (+ from pad 16) h (own size) start (+ h entry) base (<< 1 32) dyld (+ h 320)
        d (- (+ h header) code))
    (clear-bytes h size)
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
    (store4 start 20 0xd2820043)  ; mov	x3, #0x1002
    (store4 start 32 0xd28018b0)  ; mov	x16, #0xc5
    (store4 start 36 0xd4001001)  ; svc	#0x80
    (store4 start 52 (| 0x10000009 (<< (- header (+ entry 52)) 3)))  ; adr x9, code
    (launch-data start first table-size release)
    (store4 start 208 0xd2800030)  ; mov	x16, #0x1
    (store4 start 212 0xd4001001)  ; svc	#0x80
    (store8 start 216 at) (store8 start 224 entries-at)
    ;; Share a page between the downward QC stack and upward values. Leave each its full GiB.
    (store8 start 232 (+ at (<< 1 32) (- PAGE (>> PAGE 3))))
    (store8 start 248 (- (lies-at main) code))
    ;; Keep the page containing the first deferred record. Closed images can release all the data pages.
    (store8 start 256 release)
    (store4 start 268 (| 0x90000000 (<< (/ data PAGE) 5)))  ; adrp x0, first writable page (four 4 KiB units per page)
    (store4 start 276 0xd2800930)  ; mov x16, #73 (munmap)
    (store4 start 280 0xd4001001)  ; svc #0x80
    (store8 at 40 rooms)
    ;; Deferred rows stay in the file. Allocate after the last word copied at startup.
    (if (not rules) (store8 at 8 (+ memory first)))
    (image-header (+ start 336))
    ;; Byte distances from the deferred records to their rows and back to the code.
    (store4 start 420 (+ entries-at used first))
    (store8 start 432 (+ (<< 5 30) PAGE))
    (store8 start 456 after)
    (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
    (out h (+ from skip)) (out entries used) (out source first) (out (fn FIRST-OWN) table-size) (out after rest) (out (+ h from) (+ (- pad skip) 16))))
