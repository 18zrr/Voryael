# Voryael native SDK — x86_64, foreground ABI v1

Run these commands in the **unpacked SDK directory** with Clang and LLD on
the host. They produce an ELF with a fixed base, separate code/data pages
and no dynamic interpreter, system C library or OS startup code.

```sh
clang --target=x86_64-unknown-none-elf -ffreestanding -fno-stack-protector \
  -fno-pie -mno-red-zone -Iinclude -DAPP_MAIN=sample_main -c crt/start.c -o start.o
clang --target=x86_64-unknown-none-elf -ffreestanding -fno-stack-protector \
  -fno-pie -mno-red-zone -Iinclude -c examples/foreground.c -o sample.o
ld.lld --static --image-base=0x400000 -z separate-code -s start.o sample.o -o sample
```

Add `sample` to a package manifest as a regular file. Install that set
using the host signer and the installed system's `pkg` commands. For a
package named `examples`, launch `run /packages/examples/sample` in the
installed console, or `/packages/examples/sample tty` in Terminal. The sample
checks the version, private process ID and refused document/network/spawn
operations. The optional `tty` argument reads a real foreground key.

The `rust` directory is a dependency-free `no_std` crate; use a Cargo path
dependency, an entry point and `panic = "abort"` for a freestanding binary.
The installed system has no guest compiler or shared-library loader.
See `ABI.md` for the register convention, grant flags, bounds and errors.
