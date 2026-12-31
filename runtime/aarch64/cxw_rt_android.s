// CXW Freestanding ARM64 Android / Linux Runtime (zero libc, zero Rust runtime, zero Java).
// Calling convention: AAPCS64 (args x0..x7 / d0..d7, return x0 / d0, sp 16-byte aligned).
// Linux/Android AArch64 syscalls via `svc #0` with syscall number in x8:
//   56=openat, 57=close, 63=read, 64=write, 93=exit_group, 215=munmap, 222=mmap.
//
// Also exports `ANativeActivity_onCreate` hook so Android NDK can load a compiled CXW
// program as `lib/arm64-v8a/libcxw_app.so` inside a NativeActivity APK with zero Java logic!

.data
.align 3
.global cxw_rt_argc_val
.global cxw_rt_argv_ptr
cxw_rt_argc_val:
    .quad 0
cxw_rt_argv_ptr:
    .quad 0
.Lnl:
    .ascii "\n"
.Ltrue_str:
    .ascii "true\n"
.Lfalse_str:
    .ascii "false\n"

.text
.align 2
.global _start
.global cxw_rt_exit
.global cxw_rt_argc
.global cxw_rt_argv
.global cxw_rt_pow_i64
.global cxw_rt_heap_alloc
.global cxw_rt_heap_free
.global cxw_rt_open_write
.global cxw_rt_open_read
.global cxw_rt_read_fd
.global cxw_rt_write_fd
.global cxw_rt_close
.global cxw_rt_print_text
.global cxw_rt_println_text
.global cxw_rt_println_i64
.global cxw_rt_println_bool
.global cxw_rt_f64_sqrt
.global cxw_rt_f64_to_bits
.global cxw_rt_bits_to_f64
.global cxw_rt_load_i64
.global cxw_rt_store_i64
.global cxw_rt_load_f64
.global cxw_rt_store_f64
.global cxw_rt_load_u8
.global cxw_rt_store_u8
.global cxw_rt_memcpy
.global cxw_rt_streq
.global cxw_rt_buf_append_byte
.global cxw_rt_buf_append_cstr
.global cxw_rt_buf_append_i64
.global cxw_fn_rt_exit
.global cxw_fn_rt_argc
.global cxw_fn_rt_argv
.global cxw_fn_rt_pow_i64
.global cxw_fn_rt_heap_alloc
.global cxw_fn_rt_heap_free
.global cxw_fn_rt_open_write
.global cxw_fn_rt_open_read
.global cxw_fn_rt_read
.global cxw_fn_rt_read_fd
.global cxw_fn_rt_write_fd
.global cxw_fn_rt_close
.global cxw_fn_rt_print_text
.global cxw_fn_rt_println_text
.global cxw_fn_rt_println_i64
.global cxw_fn_rt_println_bool
.global cxw_fn_rt_f64_sqrt
.global cxw_fn_rt_f64_to_bits
.global cxw_fn_rt_bits_to_f64
.global cxw_fn_rt_load_i64
.global cxw_fn_rt_store_i64
.global cxw_fn_rt_load_f64
.global cxw_fn_rt_store_f64
.global cxw_fn_rt_load_u8
.global cxw_fn_rt_store_u8
.global cxw_fn_rt_memcpy
.global cxw_fn_rt_streq
.global cxw_fn_rt_buf_append_byte
.global cxw_fn_rt_buf_append_cstr
.global cxw_fn_rt_buf_append_i64
.global ANativeActivity_onCreate
.extern cxw_main

// Standalone Linux/Android CLI entrypoint
_start:
    ldr x9, [sp]
    adrp x10, cxw_rt_argc_val
    str x9, [x10, :lo12:cxw_rt_argc_val]
    add x9, sp, #8
    adrp x10, cxw_rt_argv_ptr
    str x9, [x10, :lo12:cxw_rt_argv_ptr]
    mov x29, #0
    mov x30, #0
    bl cxw_main
    mov x8, #93             // __NR_exit_group
    svc #0

// Android NativeActivity entrypoint (x0 = ANativeActivity*, x1 = savedState, x2 = savedStateSize)
// Invokes pure-CXW `cxw_main` directly with zero Java/Kotlin game loop required.
ANativeActivity_onCreate:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    bl cxw_main
    ldp x29, x30, [sp], #16
    ret

cxw_fn_rt_exit:
cxw_rt_exit:
    mov x8, #93             // __NR_exit_group
    svc #0

cxw_fn_rt_argc:
cxw_rt_argc:
    adrp x9, cxw_rt_argc_val
    ldr x0, [x9, :lo12:cxw_rt_argc_val]
    ret

cxw_fn_rt_argv:
cxw_rt_argv:
    cmp x0, #0
    blt .Largv_null
    adrp x9, cxw_rt_argc_val
    ldr x10, [x9, :lo12:cxw_rt_argc_val]
    cmp x0, x10
    bge .Largv_null
    adrp x9, cxw_rt_argv_ptr
    ldr x10, [x9, :lo12:cxw_rt_argv_ptr]
    ldr x0, [x10, x0, lsl #3]
    ret
.Largv_null:
    mov x0, #0
    ret

// cxw_rt_pow_i64(base: x0, exp: x1) -> x0
cxw_fn_rt_pow_i64:
cxw_rt_pow_i64:
    mov x9, #1
    cmp x1, #0
    ble .Lpow_done
.Lpow_loop:
    tst x1, #1
    beq .Lpow_skip
    mul x9, x9, x0
.Lpow_skip:
    mul x0, x0, x0
    lsr x1, x1, #1
    cbnz x1, .Lpow_loop
.Lpow_done:
    mov x0, x9
    ret

// cxw_rt_heap_alloc(bytes: x0) -> ptr (x0) via mmap anonymous RW (PROT_READ|PROT_WRITE=3, MAP_PRIVATE|MAP_ANONYMOUS=0x22)
// Stores allocation length in 16-byte header so cxw_rt_heap_free can call munmap accurately.
cxw_fn_rt_heap_alloc:
cxw_rt_heap_alloc:
    add x9, x0, #16
    mov x0, #0              // addr = NULL
    mov x1, x9              // length
    mov x2, #3              // PROT_READ | PROT_WRITE
    mov x3, #0x22           // MAP_PRIVATE | MAP_ANONYMOUS
    mov x4, #-1             // fd = -1
    mov x5, #0              // offset = 0
    mov x8, #222            // __NR_mmap
    svc #0
    cmn x0, #4095
    bhs .Lalloc_fail
    str x9, [x0]
    add x0, x0, #16
    ret
.Lalloc_fail:
    mov x0, #0
    ret

// cxw_rt_heap_free(ptr: x0) -> ()
cxw_fn_rt_heap_free:
cxw_rt_heap_free:
    cbz x0, .Lfree_done
    sub x0, x0, #16
    ldr x1, [x0]            // saved length
    mov x8, #215            // __NR_munmap
    svc #0
.Lfree_done:
    ret

// File I/O via openat(AT_FDCWD=-100, path, flags, mode)
cxw_fn_rt_open_write:
cxw_rt_open_write:
    mov x1, x0
    mov x0, #-100           // AT_FDCWD
    mov x2, #0x241          // O_WRONLY | O_CREAT | O_TRUNC
    mov x3, #0644
    mov x8, #56             // __NR_openat
    svc #0
    ret

cxw_fn_rt_open_read:
cxw_rt_open_read:
    mov x1, x0
    mov x0, #-100           // AT_FDCWD
    mov x2, #0              // O_RDONLY
    mov x3, #0
    mov x8, #56             // __NR_openat
    svc #0
    ret

cxw_fn_rt_read:
cxw_fn_rt_read_fd:
cxw_rt_read_fd:
    mov x8, #63             // __NR_read
    svc #0
    ret

cxw_fn_rt_write_fd:
cxw_rt_write_fd:
    mov x8, #64             // __NR_write
    svc #0
    ret

cxw_fn_rt_close:
cxw_rt_close:
    mov x8, #57             // __NR_close
    svc #0
    ret

// Console output helpers (fd = 1 stdout)
cxw_fn_rt_print_text:
cxw_rt_print_text:
    mov x1, x0
    mov x2, #0
.Lslen:
    ldrb w9, [x1, x2]
    cbz w9, .Lslen_done
    add x2, x2, #1
    b .Lslen
.Lslen_done:
    mov x0, #1
    mov x8, #64             // __NR_write
    svc #0
    ret

cxw_fn_rt_println_text:
cxw_rt_println_text:
    stp x29, x30, [sp, #-16]!
    mov x29, sp
    bl cxw_rt_print_text
    mov x0, #1
    adrp x1, .Lnl
    add x1, x1, :lo12:.Lnl
    mov x2, #1
    mov x8, #64
    svc #0
    ldp x29, x30, [sp], #16
    ret

cxw_fn_rt_println_bool:
cxw_rt_println_bool:
    cbz x0, .Lpr_false
    adrp x1, .Ltrue_str
    add x1, x1, :lo12:.Ltrue_str
    mov x2, #5
    b .Lpr_bool_go
.Lpr_false:
    adrp x1, .Lfalse_str
    add x1, x1, :lo12:.Lfalse_str
    mov x2, #6
.Lpr_bool_go:
    mov x0, #1
    mov x8, #64
    svc #0
    ret

cxw_fn_rt_println_i64:
cxw_rt_println_i64:
    sub sp, sp, #48
    add x9, sp, #47
    mov w10, #10
    strb w10, [x9]          // trailing '\n'
    mov x11, #1             // len
    mov x12, #0             // is_neg
    cmp x0, #0
    bge .Litoa_pos
    mov x12, #1
    neg x0, x0
.Litoa_pos:
    mov x13, #10
.Litoa_loop:
    udiv x14, x0, x13
    msub x15, x14, x13, x0
    add w15, w15, #48
    sub x9, x9, #1
    strb w15, [x9]
    add x11, x11, #1
    mov x0, x14
    cbnz x0, .Litoa_loop
    cbz x12, .Litoa_write
    sub x9, x9, #1
    mov w15, #45            // '-'
    strb w15, [x9]
    add x11, x11, #1
.Litoa_write:
    mov x0, #1
    mov x1, x9
    mov x2, x11
    mov x8, #64
    svc #0
    add sp, sp, #48
    ret

// Hardware ARM64 FP/NEON math & typed memory intrinsics
cxw_fn_rt_f64_sqrt:
cxw_rt_f64_sqrt:
    fsqrt d0, d0
    ret

cxw_fn_rt_f64_to_bits:
cxw_rt_f64_to_bits:
    fmov x0, d0
    ret

cxw_fn_rt_bits_to_f64:
cxw_rt_bits_to_f64:
    fmov d0, x0
    ret

cxw_fn_rt_load_i64:
cxw_rt_load_i64:
    ldr x0, [x0, x1, lsl #3]
    ret

cxw_fn_rt_store_i64:
cxw_rt_store_i64:
    str x2, [x0, x1, lsl #3]
    ret

cxw_fn_rt_load_f64:
cxw_rt_load_f64:
    ldr d0, [x0, x1, lsl #3]
    ret

cxw_fn_rt_store_f64:
cxw_rt_store_f64:
    str d0, [x0, x1, lsl #3]
    ret

cxw_fn_rt_load_u8:
cxw_rt_load_u8:
    ldrb w0, [x0, x1]
    ret

cxw_fn_rt_store_u8:
cxw_rt_store_u8:
    strb w2, [x0, x1]
    ret

// cxw_rt_memcpy(dst: x0, src: x1, len: x2) -> ()
cxw_fn_rt_memcpy:
cxw_rt_memcpy:
    cmp x2, #0
    ble .Lmc_done
    mov x9, #0
.Lmc_loop:
    ldrb w10, [x1, x9]
    strb w10, [x0, x9]
    add x9, x9, #1
    cmp x9, x2
    blt .Lmc_loop
.Lmc_done:
    ret

// cxw_rt_streq(a: x0, b: x1) -> bool (0 or 1 in x0)
cxw_fn_rt_streq:
cxw_rt_streq:
    cbz x0, .Lsq_check_null
    cbz x1, .Lsq_false
.Lsq_loop:
    ldrb w9, [x0], #1
    ldrb w10, [x1], #1
    cmp w9, w10
    bne .Lsq_false
    cbnz w9, .Lsq_loop
.Lsq_true:
    mov x0, #1
    ret
.Lsq_check_null:
    cbz x1, .Lsq_true
.Lsq_false:
    mov x0, #0
    ret

// cxw_rt_buf_append_byte(buf: x0, len: x1, byte_val: x2) -> new_len (x0)
cxw_fn_rt_buf_append_byte:
cxw_rt_buf_append_byte:
    strb w2, [x0, x1]
    add x0, x1, #1
    ret

// cxw_rt_buf_append_cstr(buf: x0, len: x1, cstr: x2) -> new_len (x0)
cxw_fn_rt_buf_append_cstr:
cxw_rt_buf_append_cstr:
    mov x9, x1
    cbz x2, .Lbac_done
.Lbac_loop:
    ldrb w10, [x2], #1
    cbz w10, .Lbac_done
    strb w10, [x0, x9]
    add x9, x9, #1
    b .Lbac_loop
.Lbac_done:
    mov x0, x9
    ret

// cxw_rt_buf_append_i64(buf: x0, len: x1, val: x2) -> new_len (x0)
cxw_fn_rt_buf_append_i64:
cxw_rt_buf_append_i64:
    sub sp, sp, #32
    add x9, sp, #31
    mov x10, #0             // digit count
    mov x11, #0             // is_neg
    cmp x2, #0
    bge .Lbai_pos
    mov x11, #1
    neg x2, x2
.Lbai_pos:
    mov x12, #10
.Lbai_loop:
    udiv x13, x2, x12
    msub x14, x13, x12, x2
    add w14, w14, #48
    strb w14, [x9]
    sub x9, x9, #1
    add x10, x10, #1
    mov x2, x13
    cbnz x2, .Lbai_loop
    cbz x11, .Lbai_copy_prep
    mov w14, #45            // '-'
    strb w14, [x9]
    sub x9, x9, #1
    add x10, x10, #1
.Lbai_copy_prep:
    add x9, x9, #1          // start of formatted bytes
.Lbai_copy:
    cbz x10, .Lbai_done
    ldrb w14, [x9], #1
    strb w14, [x0, x1]
    add x1, x1, #1
    sub x10, x10, #1
    b .Lbai_copy
.Lbai_done:
    mov x0, x1
    add sp, sp, #32
    ret
