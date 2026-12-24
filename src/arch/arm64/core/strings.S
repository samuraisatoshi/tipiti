// Pure arm64 string helpers for the TARL domain core.
// Zero OS dependencies.

#include "tarl_abi.inc"

    TEXT_SECTION

    // x0 = NUL-terminated string pointer -> x0 = byte length.
    .globl SYM(tarl_strlen)
    FUNC_ALIGN
SYM(tarl_strlen):
    mov  x1, #0
Lstrlen_loop:
    ldrb w2, [x0, x1]
    cbz  w2, Lstrlen_done
    add  x1, x1, #1
    b    Lstrlen_loop
Lstrlen_done:
    mov  x0, x1
    ret

    // x0 = s1, x1 = s2 -> w0 = 1 if equal, 0 otherwise.
    .globl SYM(tarl_streq)
    FUNC_ALIGN
SYM(tarl_streq):
Lstreq_loop:
    ldrb w2, [x0], #1
    ldrb w3, [x1], #1
    cmp  w2, w3
    b.ne Lstreq_ne
    cbz  w2, Lstreq_eq
    b    Lstreq_loop
Lstreq_ne:
    mov  w0, #0
    ret
Lstreq_eq:
    mov  w0, #1
    ret
