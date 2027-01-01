;; A position-independent Mach-O with a fixed QC arena. Only the entry and the machine
;; instructions are executable. Rows and the table remain writable.
(use "qx/shared.qc")
(def MACH-CPU 0x0100000c)
(use "qx/mach.qc")
(def CODE-LIES (+ 1024 640))     ; in the same page as the entry
(def ARGUMENTS-AT 0xd1002027)    ; sub x7, x1, #8: dyld passes argc and argv
(def ARGUMENTS-KEPT 0xf90000e0)  ; str x0, [x7]
(def MAP-FLAGS 0xd2820043)       ; mov x3, #0x1002
(def CALL-MAP 0xd28018b0)        ; mov x16, #197
(def CALL-EXIT 0xd2800030)       ; mov x16, #1
(def CALL-UNMAP 0xd2800930)      ; mov x16, #73
(def CALL-SYSTEM 0xd4001001)     ; svc #0x80
(use "qx/image-arm64.qc")
