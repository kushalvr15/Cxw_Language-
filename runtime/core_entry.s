.text
.global _start
.global cxw_rt_exit
.global cxw_rt_pow_i64
.extern cxw_main

# Freestanding Linux x86-64 entrypoint (zero libc / zero Rust runtime).
_start:
    xor %rbp, %rbp
    and $-16, %rsp
    call cxw_main
    mov %rax, %rdi
    mov $60, %rax          # SYS_exit
    syscall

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
