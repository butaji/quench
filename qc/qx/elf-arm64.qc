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
        entries (own 0) used (image-table entries open after) table-size (if open (load4 (fn 1) 16))
        first (& (+ (- (if rules (load8 at 48) gap) memory) 15) -16) rest (if table-size (& (+ (- end after) 15) -16) 0)
        bytes (+ used first rest) code (code-base) vbase FILE-AT
        from (launch-at last data table-size bytes (+ used first)) end (pages (+ from table-size bytes)) pad (- end from table-size bytes)
        ;; Keep the mapped rows aligned. Spend spare padding up front if it lets us release a whole page.
        rows (+ from used first) lead (- (pages rows) rows) skip (if (and table-size (<= lead pad)) lead (& pad 15))
        entries-at (+ (- from header) skip)
        release (if table-size (- (& (+ skip rows) (- 0 PAGE)) data) (- end data))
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
    (store4 start 20 0xd2880643) ; mov x3, #0x4032 (MAP_PRIVATE|MAP_ANON|MAP_NORESERVE|MAP_FIXED)
    (store4 start 32 0xd2801bc8) ; mov x8, #222 (SYS_mmap)
    (store4 start 36 0xd4000001) ; svc #0
    (store4 start 52 (enc-adr 9 (- header (+ entry 52)))) ; adr x9, code
    (launch-data start first table-size release)
    (store4 start 208 0xd2800bc8) ; mov x8, #94 (SYS_exit_group)
    (store4 start 212 0xd4000001) ; svc #0
    (store8 start 216 at) (store8 start 224 entries-at)
    (store8 start 232 (+ at (<< 1 32) (- PAGE (>> PAGE 3))))
    (store8 start 248 (- (lies-at main) code))
    (store8 start 256 release)
    (store4 start 268 (enc-adrp 0 (/ data 4096))) ; adrp x0, first writable page (4 KiB units)
    (store4 start 276 0xd2801ae8) ; mov x8, #215 (SYS_munmap)
    (store4 start 280 0xd4000001) ; svc #0
    (store8 at 40 rooms)
    (if (not rules) (store8 at 8 (+ memory first)))
    (image-header (+ start 336))
    (store4 start 420 (+ entries-at used first))
    (store8 start 432 (+ (<< 5 30) PAGE))
    (store8 start 456 after)
    (store8 FD 0 (sys 2 (+ name 8) 577 0x1ed))
    (out h (+ from skip)) (out entries used) (out source first) (out (fn FIRST-OWN) table-size) (out after rest) (out (+ h from) (+ (- pad skip) 16))))
