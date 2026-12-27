/* Linker script for the Limine native-protocol kernel. */

ENTRY(limine_start)

PHDRS
{
    requests PT_LOAD FLAGS(6);
    text PT_LOAD FLAGS(5);
    rodata PT_LOAD FLAGS(4);
    data PT_LOAD FLAGS(6);
    dynamic PT_DYNAMIC FLAGS(4);
}

SECTIONS
{
    . = 0xFFFFFFFF80000000;

    .limine_requests_start : AT(0x100000) ALIGN(8) {
        *(.limine_requests_start)
    } :requests

    .limine_requests : ALIGN(8) {
        *(.limine_requests)
    } :requests

    .limine_requests_end : ALIGN(8) {
        *(.limine_requests_end)
    } :requests

    .text : ALIGN(4096) {
        __text_start = .;
        *(.text .text.*)
        __text_end = .;
    } :text

    . = ALIGN(4096);
    .note.gnu.build-id : ALIGN(4) {
        __build_note = .;
        *(.note.gnu.build-id)
        __build_note_end = .;
    } :rodata

    .rodata : ALIGN(4096) {
        *(.rodata .rodata.*)
        *(.gcc_except_table .gcc_except_table.*)
        *(.eh_frame .eh_frame.*)
    } :rodata

    /* Limine resolves relative references before installing the page
       permissions. Seal the pointers, GOT and relocation metadata too. */
    .dynsym : { *(.dynsym) } :rodata
    .dynstr : { *(.dynstr) } :rodata
    .gnu.hash : { *(.gnu.hash) } :rodata
    .hash : { *(.hash) } :rodata
    .rela.dyn : { *(.rela.dyn) } :rodata
    .data.rel.ro : {
        *(.data.rel.ro .data.rel.ro.*)
        *(.got .got.*)
    } :rodata
    .dynamic : { *(.dynamic) } :rodata :dynamic

    .data : ALIGN(4096) {
        __data_start = .;
        *(.data .data.*)
    } :data

    .bss : ALIGN(4096) {
        *(.bss .bss.*)
        *(COMMON)
    } :data

    /DISCARD/ : {
        *(.note.GNU-stack)
        *(.comment)
        *(.multiboot2)
        *(.note.Xen)
    }
}
