---
card: CD-016
epic: EP-006
status: backlog
tags:
    - mount
    - nfs3
    - vfs
    - streaming
title: Implement Read-Only Virtual Disk Mount via Loopback NFSv3
---
# Implement Read-Only Virtual Disk Mount via Loopback NFSv3

## Overview

This card adds the `tipiti mount` command to expose any `.tipiti` or legacy `.tarl` archive as a read-only virtual disk.
It implements a pure Rust virtual filesystem with a bounded LRU block cache and a loopback-only MOUNT v3 plus NFSv3 server.
Users can browse and stream-read compressed files directly through OS tools without extracting them to disk.

## Functional Requirements

- Build a virtual directory tree from the archive central index without reading block payloads.
- Track prefix-sum block offsets per file for logarithmic random-access seeks.
- Decode only blocks overlapping a requested byte range using a bounded LRU cache.
- Bind the ONC-RPC TCP server strictly to `127.0.0.1` with a 2 MiB fragment limit.
- Implement MOUNT v3 procedures `NULL`, `MNT`, `UMNT`, `UMNTALL`, and `EXPORT`.
- Implement NFSv3 read-only procedures `NULL`, `GETATTR`, `LOOKUP`, `ACCESS`, `READ`, `READDIR`, `READDIRPLUS`, `FSSTAT`, `FSINFO`, and `PATHCONF`.
- Reject all write and mutate NFSv3 procedures with `NFS3ERR_ROFS`.
- Add `tipiti mount <archive> [mountpoint] [--serve-only] [--cache-size SIZE] [--port PORT]`.
- Handle `SIGINT` and `SIGTERM` cleanly to unmount and stop the loopback server.

## Architecture and Interfaces

- `crates/tipiti-core/src/vfs.rs` exports `VfsAttr` and `VirtualFs`.
- `crates/tipiti-core/src/nfs3.rs` exports `Nfs3Server` using pure `std::net`.
- `crates/tipiti-cli/src/mount_cmd.rs` implements `cmd_mount` with OS mount and unmount calls.
- Adds a tiny POSIX signal flag helper in `crates/tipiti-hw/native/sys_os.c`.
- Keeps zero external crates and every source file at 540 lines or fewer.

## Verification Plan

- Run unit tests for `VirtualFs` nested directories, cross-block reads, EOF, and LRU eviction.
- Run loopback TCP XDR tests against `Nfs3Server` covering MOUNT, LOOKUP, READDIRPLUS, READ, and WRITE rejection.
- Perform a live macOS `/sbin/mount_nfs` mount, verify `shasum -a 256` on mounted files, and confirm clean unmount.

## Out of Scope

- Read-write virtual mounts or kernel extensions.
- Binding NFSv3 to any non-loopback interface.
