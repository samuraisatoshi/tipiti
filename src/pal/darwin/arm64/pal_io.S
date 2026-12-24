// Darwin arm64 PAL IO adapter over Apple libSystem.
// Raw syscalls are unstable on Darwin, so IO delegates to libSystem.

#include "tarl_abi.inc"

    TEXT_SECTION

    .globl SYM(pal_write)
    FUNC_ALIGN
SYM(pal_write):
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    bl  SYM(write)
    ldp x29, x30, [sp], #16
    ret

    .globl SYM(pal_exit)
    FUNC_ALIGN
SYM(pal_exit):
    b   SYM(exit)
