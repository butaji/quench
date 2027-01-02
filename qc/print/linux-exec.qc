;; Where the stack ends, at most BYTES below its top, Linux calls HANDLER on a small stack of its own.
(room OWN-STACK 65536)
(def SIGNAL-ADDRESS 16)     ; where what the handler gets says the address
(def (stack-guarded handler bytes)
  (let (a (fresh 32))
    (store8 a 0 bytes) (store8 a 8 bytes) (sys 160 3 a)
    (store8 a 0 OWN-STACK) (store8 a 8 0) (store8 a 16 65536) (sys 131 a 0)
    (store8 a 0 handler) (store8 a 8 0x4c000004) (store8 a 16 handler) (store8 a 24 0)      ; siginfo, on that stack, again and again
    (sys 13 11 a 0 8)))

;; Linux images are executable without a platform signature.
(def (signed path) 0)
;; how the library opens files: the number of the call, and what is added to the way they are used if they are made new, or written behind their end
(def OPEN-AS 2) (def OPEN-NEW 576) (def OPEN-MORE 1088)
(def (os-cwd-fill buf)
  (let (path (fresh 16))
    (store1 path 0 47) (store1 path 1 112) (store1 path 2 114) (store1 path 3 111)
    (store1 path 4 99) (store1 path 5 47) (store1 path 6 115) (store1 path 7 101)
    (store1 path 8 108) (store1 path 9 102) (store1 path 10 47) (store1 path 11 99)
    (store1 path 12 119) (store1 path 13 100) (store1 path 14 0)
    (let (n (sys 89 path buf 4095))
      (if (and (> n 0) (< n 4095)) (do (store1 (+ buf n) 0 0) 1) 0))))
(def (pipe-made at) (sys 293 at 0x80000))
(def (terminal? fd) (= (sys 16 fd 0x5401 (fresh 128)) 0))
