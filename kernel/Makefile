# Makefile for Voryael kernel build

TARGET := x86_64-unknown-none
KERNEL_NAME := kernel.bin
SRC_DIR := src
ARCH_DIR := $(SRC_DIR)/arch/x86_64
BUILD_DIR := build

WORKSPACE_TARGET := ../target/$(TARGET)/release
HOST_TARGET := ../target/release

CARGO := cargo
# Hardware IRQ frames are pushed on the active kernel stack. The usual
# user-space SysV red zone below RSP is not available to kernel code.
KERNEL_RUSTFLAGS := $(RUSTFLAGS) -C no-redzone=yes -C force-frame-pointers=yes
AS := as
ASFLAGS := --64
LD := ld --build-id=sha1

OBJS := $(BUILD_DIR)/startup.o $(BUILD_DIR)/interrupts.o $(BUILD_DIR)/syscalls.o
LIMINE_OBJS := $(BUILD_DIR)/limine.o $(BUILD_DIR)/interrupts.o $(BUILD_DIR)/syscalls.o
LIMINE_IMAGE := kernel-limine.bin
# With a nonzero high-half link address GNU ld may mark -pie ET_EXEC.
# Limine only slides ET_DYN. Bind every definition locally; no runtime linker.
LIMINE_FLAGS := -shared -Bsymbolic --no-undefined --exclude-libs ALL \
                --no-dynamic-linker -z text -z max-page-size=0x1000

.PHONY: all clean build build-rust qemu image image-limine

all: $(KERNEL_NAME)

# Build a linked kernel image using the host static library. This is the image
# used by the Limine boot-image script when the bare-metal target is absent.
image:
	@RUSTFLAGS="$(KERNEL_RUSTFLAGS)" $(CARGO) build -p voryael-kernel --release $(CARGO_BUILD_FLAGS)
	@mkdir -p $(BUILD_DIR)
	$(AS) $(ASFLAGS) $(ARCH_DIR)/startup.s -o $(BUILD_DIR)/startup.o
	$(AS) $(ASFLAGS) $(ARCH_DIR)/interrupts.s -o $(BUILD_DIR)/interrupts.o
	$(AS) $(ASFLAGS) $(ARCH_DIR)/syscalls.s -o $(BUILD_DIR)/syscalls.o
	$(LD) -n -T linker.ld $(OBJS) $(HOST_TARGET)/libvoryael_kernel.a -o $(KERNEL_NAME)
	@echo "Kernel image ready: $(KERNEL_NAME)"

# Native Limine-protocol image (real linear framebuffer).
ifneq (,$(findstring installed-system,$(CARGO_BUILD_FLAGS)))
APP_TAR := $(abspath ../target/apps-stage/apps.tar)
APP_NOTICES := $(abspath ../target/apps-stage/app-licenses.zip)
image-limine: export VORYAEL_APPS_ARCHIVE := $(APP_TAR)
image-limine: $(APP_TAR) $(APP_NOTICES)
$(APP_TAR) $(APP_NOTICES) &: $(shell find ../userland/apps ../gui/voryael-ui -path '*/target' -prune -o -type f -print) ../LICENSES/Noctalia-MIT.txt ../tools/build_apps.py ../userland/examples/foreground.c ../userland/include/voryael.h ../userland/include/zenith.h
	python3 ../tools/build_apps.py
endif
image-limine:
	@RUSTFLAGS="$(KERNEL_RUSTFLAGS)" $(CARGO) build -p voryael-kernel --release $(CARGO_BUILD_FLAGS)
	@mkdir -p $(BUILD_DIR)
	$(AS) $(ASFLAGS) $(ARCH_DIR)/limine.s -o $(BUILD_DIR)/limine.o
	$(AS) $(ASFLAGS) $(ARCH_DIR)/interrupts.s -o $(BUILD_DIR)/interrupts.o
	$(AS) $(ASFLAGS) $(ARCH_DIR)/syscalls.s -o $(BUILD_DIR)/syscalls.o
	$(LD) $(LIMINE_FLAGS) -T linker-limine.ld $(LIMINE_OBJS) $(HOST_TARGET)/libvoryael_kernel.a -o $(LIMINE_IMAGE)
	python3 ../tools/check_limine.py $(LIMINE_IMAGE)
	@echo "Limine kernel image ready: $(LIMINE_IMAGE)"

$(BUILD_DIR)/%.o: $(ARCH_DIR)/%.s
	@mkdir -p $(BUILD_DIR)
	$(AS) $(ASFLAGS) $< -o $@

build-rust:
	@echo "Building Rust kernel library for $(TARGET)..."
	$(CARGO) build --target=$(TARGET) --release

$(KERNEL_NAME): build-rust $(OBJS)
	@echo "Linking kernel..."
	$(LD) -n -T linker.ld $(OBJS) $(WORKSPACE_TARGET)/libvoryael_kernel.a -o $@
	@echo "Kernel image: $@"

# Interactive PVH smoke. The default 128 MiB is smaller than the image's
# memory footprint including BSS. Use tools/check_kernel.py --pvh for CI.
qemu: image
	@echo "Booting $(KERNEL_NAME) in QEMU (serial + VGA console)..."
	@timeout 8 qemu-system-x86_64 -m 512 -kernel $(KERNEL_NAME) -display none -serial stdio -no-reboot || test $$? -eq 124

clean:
	rm -rf $(BUILD_DIR)
	rm -f $(KERNEL_NAME) $(LIMINE_IMAGE)

build: clean all
