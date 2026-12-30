.text
.global cxw_rt_write_stdout
.global cxw_rt_print_text
.global cxw_rt_println_text
.global cxw_rt_print_i64
.global cxw_rt_println_i64
.global cxw_rt_println_bool

# cxw_rt_write_stdout(ptr: *const u8, len: u64) -> i64
cxw_rt_write_stdout:
    mov %rsi, %rdx          # len
    mov %rdi, %rsi          # buf
    mov $1, %rdi            # fd = stdout
    mov $1, %rax            # SYS_write
    syscall
    ret

# cxw_rt_print_text(cstr: *const u8) -> void
cxw_rt_print_text:
    test %rdi, %rdi
    jz .Lpt_done
    mov %rdi, %rsi
    xor %rdx, %rdx
.Lpt_len:
    cmpb $0, (%rsi, %rdx, 1)
    je .Lpt_write
    inc %rdx
    jmp .Lpt_len
.Lpt_write:
    mov $1, %rdi
    mov $1, %rax            # SYS_write
    syscall
.Lpt_done:
    ret

# cxw_rt_println_text(cstr: *const u8) -> void
cxw_rt_println_text:
    sub $8, %rsp
    call cxw_rt_print_text
    movb $10, (%rsp)        # '\n'
    mov %rsp, %rsi
    mov $1, %rdi
    mov $1, %rdx
    mov $1, %rax            # SYS_write
    syscall
    add $8, %rsp
    ret

# cxw_rt_print_i64(val: i64) -> void
cxw_rt_print_i64:
    sub $32, %rsp
    lea 31(%rsp), %rsi      # write digits backwards from end of buffer
    mov %rdi, %rax
    xor %r8d, %r8d          # negative flag = 0
    test %rax, %rax
    jns .Lpi_conv_start
    mov $1, %r8d            # negative flag = 1
    neg %rax                # handles INT64_MIN safely in unsigned div below!
.Lpi_conv_start:
    xor %rcx, %rcx          # digit count
    mov $10, %r9
.Lpi_loop:
    xor %rdx, %rdx
    div %r9                 # unsigned divide rdx:rax by 10
    add $48, %dl            # '0' + remainder
    mov %dl, (%rsi)
    dec %rsi
    inc %rcx
    test %rax, %rax
    jnz .Lpi_loop
    test %r8d, %r8d
    jz .Lpi_emit
    movb $45, (%rsi)        # '-'
    dec %rsi
    inc %rcx
.Lpi_emit:
    inc %rsi                # point to first byte
    mov %rcx, %rdx          # length
    mov $1, %rdi            # stdout
    mov $1, %rax            # SYS_write
    syscall
    add $32, %rsp
    ret

# cxw_rt_println_i64(val: i64) -> void
cxw_rt_println_i64:
    sub $8, %rsp
    call cxw_rt_print_i64
    movb $10, (%rsp)
    mov %rsp, %rsi
    mov $1, %rdi
    mov $1, %rdx
    mov $1, %rax
    syscall
    add $8, %rsp
    ret

# cxw_rt_println_bool(val: bool/i64) -> void
cxw_rt_println_bool:
    test %rdi, %rdi
    jz .Lpb_false
    lea .Lstr_true(%rip), %rdi
    jmp cxw_rt_println_text
.Lpb_false:
    lea .Lstr_false(%rip), %rdi
    jmp cxw_rt_println_text

.section .rodata
.Lstr_true:
    .asciz "true"
.Lstr_false:
    .asciz "false"

.section .note.GNU-stack,"",@progbits
