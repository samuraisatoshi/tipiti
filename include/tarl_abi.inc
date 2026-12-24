// Cross-OS assembly ABI macros for LLVM/GAS (.S).
// Use // comments only so the C preprocessor never misparses directives.

#ifndef TARL_ABI_INC
#define TARL_ABI_INC

#if defined(__APPLE__)
#define SYM(name) _##name
#define TEXT_SECTION .text
#define RODATA_SECTION .section __TEXT,__const
#define FUNC_ALIGN .p2align 2
#elif defined(_WIN32)
#define SYM(name) name
#define TEXT_SECTION .text
#define RODATA_SECTION .section .rdata,"dr"
#define FUNC_ALIGN .p2align 4
#else
#define SYM(name) name
#define TEXT_SECTION .text
#define RODATA_SECTION .section .rodata
#define FUNC_ALIGN .p2align 2
#endif

#if defined(__aarch64__)
#if defined(__APPLE__)
.macro LOAD_ADDR reg, sym
    adrp \reg, \sym@PAGE
    add  \reg, \reg, \sym@PAGEOFF
.endm
#else
.macro LOAD_ADDR reg, sym
    adrp \reg, \sym
    add  \reg, \reg, :lo12:\sym
.endm
#endif
#endif

#endif
