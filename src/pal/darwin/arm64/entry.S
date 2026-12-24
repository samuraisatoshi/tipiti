// Darwin arm64 composition root bridging libSystem _main to tarl_main.

#include "tarl_abi.inc"

    TEXT_SECTION

    .globl SYM(main)
    FUNC_ALIGN
SYM(main):
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    bl  SYM(tarl_main)
    bl  SYM(pal_exit)
    brk #0
