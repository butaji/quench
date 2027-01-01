;; ELF64 executable for AArch64 Linux with a fixed QC arena.
(use "qx/shared.qc")
;; The file lies outside of the arena, which is mapped over what was there. Its code finds everything else by distance.
(def FILE-AT 0x10000000)
(def CODE-LIES PAGE)
(def (elf-phdr p flags off size)
  (store4 p 0 1) (store4 p 4 flags) (store8 p 8 off)
  (store8 p 16 (+ FILE-AT off)) (store8 p 24 (+ FILE-AT off)) (store8 p 32 size) (store8 p 40 size) (store8 p 48 PAGE))
;; EM_AARCH64 (183), ET_EXEC (2), 2 PT_LOAD segments (RX text/code, RW data).
(def (file-begun h entry data end)
  (store8 h 0 0x00010102464c457f)
  (store2 h 16 2) (store2 h 18 183) (store4 h 20 1)
  (store8 h 24 (+ FILE-AT entry)) (store8 h 32 64)
  (store2 h 52 64) (store2 h 54 56) (store2 h 56 2)
  (elf-phdr (+ h 64) 5 0 data)
  (elf-phdr (+ h 120) 6 data (- end data)))
(def ARGUMENTS-AT 0x910003e7)    ; mov x7, sp
(def ARGUMENTS-KEPT 0xd503201f)  ; nop
(def MAP-FLAGS 0xd2880643)       ; mov x3, #0x4032 (MAP_PRIVATE|MAP_ANON|MAP_NORESERVE|MAP_FIXED)
(def CALL-MAP 0xd2801bc8)        ; mov x8, #222
(def CALL-EXIT 0xd2800bc8)       ; mov x8, #94
(def CALL-UNMAP 0xd2801ae8)      ; mov x8, #215
(def CALL-SYSTEM 0xd4000001)     ; svc #0
(use "qx/image-arm64.qc")
