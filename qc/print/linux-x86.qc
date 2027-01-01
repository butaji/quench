(def DIRECTORY-FLAG 0x10000)
(def STAT-MODE 24)
(def HOST-MAC 0)
;; Linux x86-64: QC's canonical syscall numbers and registers match the kernel ABI directly.
(def (system-instruction i) (do (b 15) (b 5) (put-text)))
