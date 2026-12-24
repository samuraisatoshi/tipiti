// Pure arm64 CLI entrypoint and flag dispatcher for tarl.
// Calls only domain helpers and the PAL port boundary.

#include "tarl_abi.inc"
#include "tarl_pal.inc"
#include "tarl_format.inc"

    TEXT_SECTION

    // w0 = fd, x1 = NUL-terminated string pointer -> x0 = pal_write result.
    FUNC_ALIGN
Lwrite_cstr:
    stp x29, x30, [sp, #-32]!
    stp x19, x20, [sp, #16]
    mov x29, sp
    mov w19, w0
    mov x20, x1
    mov x0, x20
    bl  SYM(tarl_strlen)
    mov x2, x0
    mov x1, x20
    mov w0, w19
    bl  SYM(pal_write)
    ldp x19, x20, [sp, #16]
    ldp x29, x30, [sp], #32
    ret

    // w0 = argc, x1 = argv -> w0 = process exit code.
    .globl SYM(tarl_main)
    FUNC_ALIGN
SYM(tarl_main):
    stp x29, x30, [sp, #-32]!
    stp x19, x20, [sp, #16]
    mov x29, sp
    mov x20, x1

    cmp w0, #2
    b.lt Lcli_usage_err

    ldr x19, [x20, #8]

    mov x0, x19
    LOAD_ADDR x1, Lflag_version
    bl  SYM(tarl_streq)
    cbnz w0, Lcli_version

    mov x0, x19
    LOAD_ADDR x1, Lflag_v_short
    bl  SYM(tarl_streq)
    cbnz w0, Lcli_version

    mov x0, x19
    LOAD_ADDR x1, Lflag_help
    bl  SYM(tarl_streq)
    cbnz w0, Lcli_help

    mov x0, x19
    LOAD_ADDR x1, Lflag_h_short
    bl  SYM(tarl_streq)
    cbnz w0, Lcli_help

    mov w0, #PAL_STDERR
    LOAD_ADDR x1, Lmsg_unknown
    bl  Lwrite_cstr
    mov w0, #TARL_EXIT_ERR
    b   Lcli_done

Lcli_usage_err:
    mov w0, #PAL_STDERR
    LOAD_ADDR x1, Lmsg_help
    bl  Lwrite_cstr
    mov w0, #TARL_EXIT_USAGE
    b   Lcli_done

Lcli_version:
    mov w0, #PAL_STDOUT
    LOAD_ADDR x1, Lmsg_version
    bl  Lwrite_cstr
    mov w0, #TARL_EXIT_OK
    b   Lcli_done

Lcli_help:
    mov w0, #PAL_STDOUT
    LOAD_ADDR x1, Lmsg_help
    bl  Lwrite_cstr
    mov w0, #TARL_EXIT_OK

Lcli_done:
    ldp x19, x20, [sp, #16]
    ldp x29, x30, [sp], #32
    ret

    RODATA_SECTION

Lflag_version:
    .asciz "--version"
Lflag_v_short:
    .asciz "-V"
Lflag_help:
    .asciz "--help"
Lflag_h_short:
    .asciz "-h"

Lmsg_version:
    .asciz "tarl 0.1.0 (darwin-arm64, format tarl-v1 + ustar/PAX)\n"

Lmsg_help:
    .ascii "Usage: tarl <command> [options]\n"
    .ascii "\n"
    .ascii "Pure Assembly indexed archiver evolving POSIX tar.\n"
    .ascii "\n"
    .ascii "Planned commands:\n"
    .ascii "  create   Create a .tarl v1 archive\n"
    .ascii "  list     List archive entries from the central index\n"
    .ascii "  extract  Extract files from .tarl or POSIX tar archives\n"
    .ascii "  verify   Verify header, index, and block checksums\n"
    .ascii "  convert  Convert between POSIX tar and .tarl v1\n"
    .ascii "\n"
    .ascii "Options:\n"
    .ascii "  -V, --version  Show version information\n"
    .asciz "  -h, --help     Show this help message\n"

Lmsg_unknown:
    .ascii "tarl: unknown argument\n"
    .asciz "Run 'tarl --help' for usage.\n"
