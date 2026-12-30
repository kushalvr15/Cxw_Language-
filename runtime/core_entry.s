.data
.align 8
.global cxw_rt_argc_val
.global cxw_rt_argv_ptr
cxw_rt_argc_val:
    .quad 0
cxw_rt_argv_ptr:
    .quad 0

.text
.global _start
.global cxw_rt_exit
.global cxw_rt_pow_i64
.global cxw_rt_argc
.global cxw_rt_argv
.extern cxw_main

# Freestanding Linux x86-64 entrypoint (zero libc / zero Rust runtime).
# On Linux x86-64 process entry:
#   0(%rsp) = argc
#   8(%rsp) = argv[0] ... argv[argc-1], NULL
_start:
    mov 0(%rsp), %rax
    mov %rax, cxw_rt_argc_val(%rip)
    lea 8(%rsp), %rax
    mov %rax, cxw_rt_argv_ptr(%rip)
    xor %rbp, %rbp
    and $-16, %rsp
    call cxw_main
    mov %rax, %rdi
    mov $60, %rax          # SYS_exit
    syscall

# cxw_rt_argc() -> i64
cxw_rt_argc:
    mov cxw_rt_argc_val(%rip), %rax
    ret

# cxw_rt_argv(index: i64) -> *const u8 (or 0 if out of range)
cxw_rt_argv:
    cmp $0, %rdi
    jl .Largv_null
    cmp cxw_rt_argc_val(%rip), %rdi
    jge .Largv_null
    mov cxw_rt_argv_ptr(%rip), %rax
    mov (%rax, %rdi, 8), %rax
    ret
.Largv_null:
    xor %rax, %rax
    ret

# cxw_rt_exit(code: i64) -> noreturn
cxw_rt_exit:
    mov $60, %rax          # SYS_exit
    syscall

# cxw_rt_pow_i64(base: i64, exp: i64) -> i64
cxw_rt_pow_i64:
    mov $1, %rax
    test %rsi, %rsi
    jle .Lpow_done
.Lpow_loop:
    test $1, %rsi
    jz .Lpow_skip_mul
    imul %rdi, %rax
.Lpow_skip_mul:
    imul %rdi, %rdi
    shr $1, %rsi
    jnz .Lpow_loop
.Lpow_done:
    ret

.section .note.GNU-stack,"",@progbits
