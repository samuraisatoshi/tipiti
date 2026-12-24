// Platform Abstraction Layer (PAL) port constants and register ABI contract.
// See vault/00-Architecture/tarl-architecture.md for full OS adapter details.

#ifndef TARL_PAL_INC
#define TARL_PAL_INC

.equ PAL_STDIN,  0
.equ PAL_STDOUT, 1
.equ PAL_STDERR, 2

// Active ports (AAPCS64: x0..x2 args, x0 return; SysV x64: rdi,rsi,rdx; Win64: rcx,rdx,r8):
//   pal_write(fd, buf, len) -> bytes written or negative error
//   pal_exit(code)          -> noreturn
// Planned ports: pal_read, pal_open, pal_close, pal_stat, pal_mkdir, pal_seek

#endif
