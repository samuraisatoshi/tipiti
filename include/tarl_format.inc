// TARL version, container layout, and CLI exit-code constants.
// See vault/00-Architecture/tarl-format-spec.md for the binary specification.

#ifndef TARL_FORMAT_INC
#define TARL_FORMAT_INC

.equ TARL_VERSION_MAJOR,  0
.equ TARL_VERSION_MINOR,  1
.equ TARL_VERSION_PATCH,  0

.equ TARL_FORMAT_VERSION, 1
.equ TARL_HEADER_SIZE,    64
.equ TARL_FOOTER_SIZE,    32

.equ TARL_EXIT_OK,        0
.equ TARL_EXIT_ERR,       1
.equ TARL_EXIT_USAGE,     2

#endif
