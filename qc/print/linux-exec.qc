;; Linux x86-64 executable pages are 4 KiB.
(def EXEC-PAGE 4096)
(def (publish from size)
  (let (page EXEC-PAGE start (& from (- 0 page)) end (& (+ from size (- page 1)) (- 0 page)))
    (if (= size 0) 0 (sys 10 start (- end start) 5))))

;; Where the stack ends, at most BYTES below its top, Linux calls HANDLER on a small stack of its own.
(room OWN-STACK 65536)
(def (stack-guarded handler bytes)
  (let (a (fresh 32))
    (store8 a 0 bytes) (store8 a 8 bytes) (sys 160 3 a)
    (store8 a 0 OWN-STACK) (store8 a 8 0) (store8 a 16 65536) (sys 131 a 0)
    (store8 a 0 handler) (store8 a 8 0x4c000004) (store8 a 16 handler) (store8 a 24 0)      ; siginfo, on that stack, again and again
    (sys 13 11 a 0 8)))

;; Linux images are executable without a platform signature.
(def (signed path) 0)

(def (code-align)
  (let (p (pages (take 0))) (store8 (fn 0) 8 p) p))
