# Receiver call

This probe isolates an inherited method call whose receiver is one stable object. The JS method
uses the same multiply, add and remainder as the inline C function. One round
performs 64 calls. It leaves out prototype-chain changes, receiver
polymorphism, allocation inside the loop and array indexing.

The receiver is initialized before the loop, and the final result is printed.
Outputs are checked at zero, one, seven and 100 rounds before counting the
N/3N instruction slope. The C control uses an inline function and the same
loop bounds and arithmetic. This measures the cost remaining between a known
object's call and direct scalar work.

## Evidence

On the pinned 2c96743e18 runtime with B-CLASSES still colliding with OF-ROW,
the slopes were 18.08 instructions/call for C, 31.31 for AOT, 909.28 for
default and 881.70 for no-JIT. After moving the block selector below the
reserved row bit, default and no-JIT returned to 285.28 and 257.70. AOT and C
stayed at 31.31 and 18.08. The clean b735 control measured the same
285.28/257.70 runtime slopes. `round.py --rounds 100` checked outputs across
all modes at 7, 100 and 300 rounds; a separate control checked zero and one.

The AOT hot body has already folded the receiver bias into constants. Numeric
range and tag checks plus the remainder sequence remain; the measured body does
not contain method lookup. Its residual 13.23-instruction gap to C is not
evidence for a general call-folding rule. The class-selector correction
restores the interpreter’s class tracking and leaves AOT unchanged.
