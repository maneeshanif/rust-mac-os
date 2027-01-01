#!/bin/sh
# Builds nova-os.iso. Linux/WSL: needs rustc + rust-src, grub-pc-bin,
# grub-efi-amd64-bin, xorriso, mtools. RUSTC/CARGO/RUST_SRC can override tools.
set -e
cd "$(dirname "$0")"
export RUSTC_BOOTSTRAP=1
[ -n "$RUST_SRC" ] && export __CARGO_TESTS_ONLY_SRC_ROOT="$RUST_SRC"
# The cipher crates must use plain code: the kernel has no SSE.
(cd kernel && "${CARGO:-cargo}" build --release --config 'build.rustflags=["--cfg","chacha20_force_soft","--cfg","poly1305_force_soft","--cfg","curve25519_dalek_backend=\"serial\""]')
rm -rf build && mkdir -p build/boot/grub
cp kernel/target/x86_64-unknown-none/release/nova-kernel build/boot/kernel.elf
printf 'set timeout=3\ninsmod all_video\nmenuentry "NovaOS" {\n  multiboot2 /boot/kernel.elf\n  boot\n}\nmenuentry "NovaOS Recovery" {\n  multiboot2 /boot/kernel.elf recovery\n  boot\n}\n' > build/boot/grub/grub.cfg
grub-mkrescue -o nova-os.iso build 2>/dev/null
rm -rf build
