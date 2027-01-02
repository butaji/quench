# JavaScript array-to-primitive visibility

The loose-equality fixture already checks `[1] == 1`. On 71f090d8ca, its AOT image returned false while Node and the non-AOT Quench modes returned true. In `one-answer`, the `js-show-array` case recorded that the array was shown and that its length was asked, but did not mark the length as read at large. The generic `js-joined` path can then specialize the length as an unboxed number before converting the array to text for equality.

The fix calls `one-at-large m 0` before `length-asked m 0` in that case. This keeps the length available in the generic representation used by array-to-primitive coercion. It does not change member traversal or add runtime stores.

On a private 71f090d8ca build, `tests/loose.js` then matched `tests/loose.txt` byte for byte in AOT, default and no-JIT modes. A separate control with single-element and nested arrays, explicit `valueOf`/`toString`, and an array changed between coercions matched Node in default and no-JIT modes. The generated AOT showed the distinction: the failing image initialized the array length slot to zero; the fixed image stored the tagged length before the same comparison. The canonical V7 RayTrace AOT image on this 71f source remained 398,992 bytes, with empty output for zero rounds and `RayTrace 1` for one round.

The one-line fix was also applied to 1c311af7e1. Its existing loose-equality regression passed in AOT, default and no-JIT modes.
