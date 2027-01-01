(def HOST-MAC 0)
(def (codesigned path name) 0)     ; its programs run without a signature
;; Linux x86-64: QC's canonical syscall numbers and registers match the kernel ABI directly.
(def (system-instruction i) (do (b 15) (b 5) (put-text)))
