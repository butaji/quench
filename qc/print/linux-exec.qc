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
;; Two ends of a pipe, to read and to write, that no other program gets: 4 bytes each
(def (pipe-made at) (sys 293 at 0x80000))
(def (terminal? fd) (= (sys 16 fd 0x5401 (fresh 128)) 0))
