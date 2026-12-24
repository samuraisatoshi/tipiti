.PHONY: all darwin-arm64 test targets clean

HOST_OS   := $(shell uname -s | tr '[:upper:]' '[:lower:]')
HOST_ARCH := $(shell uname -m)
HOST_TGT  := $(HOST_OS)-$(HOST_ARCH)

AS        := clang
ASFLAGS   := -arch arm64 -Iinclude
LDFLAGS   := -arch arm64

BUILD_DIR := build/darwin-arm64
BIN_DIR   := bin
BIN       := $(BIN_DIR)/tarl-darwin-arm64
SYMLINK   := $(BIN_DIR)/tarl

DARWIN_ARM64_SRCS := \
	src/pal/darwin/arm64/entry.S \
	src/pal/darwin/arm64/pal_io.S \
	src/arch/arm64/core/strings.S \
	src/arch/arm64/core/cli.S

DARWIN_ARM64_OBJS := $(patsubst %.S,$(BUILD_DIR)/%.o,$(DARWIN_ARM64_SRCS))

all: $(HOST_TGT)

darwin-arm64: $(BIN) $(SYMLINK)

$(BUILD_DIR)/%.o: %.S include/tarl_abi.inc include/tarl_pal.inc include/tarl_format.inc
	@mkdir -p $(dir $@)
	$(AS) $(ASFLAGS) -c $< -o $@

$(BIN): $(DARWIN_ARM64_OBJS)
	@mkdir -p $(BIN_DIR)
	$(AS) $(LDFLAGS) $(DARWIN_ARM64_OBJS) -o $@

$(SYMLINK): $(BIN)
	@ln -sf $(notdir $(BIN)) $@

test: darwin-arm64
	@./tests/smoke_darwin_arm64.sh $(BIN)

targets:
	@echo "Tier-1 targets:"
	@echo "  darwin-arm64   active   (Mach-O, libSystem)"
	@echo "  darwin-x86_64  planned  (Mach-O, libSystem)"
	@echo "  linux-arm64    planned  (ELF static, raw svc #0 - CD-002)"
	@echo "  linux-x86_64   planned  (ELF static, raw syscall - CD-002)"
	@echo "  windows-arm64  planned  (PE/COFF, kernel32.dll - CD-003)"
	@echo "  windows-x86_64 planned  (PE/COFF, kernel32.dll - CD-003)"

clean:
	rm -rf build $(BIN_DIR)
