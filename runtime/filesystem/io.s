.text
.global cxw_rt_write_stdout
.global cxw_rt_print_text
.global cxw_rt_println_text
.global cxw_rt_print_i64
.global cxw_rt_println_i64
.global cxw_rt_println_bool
.global cxw_rt_println_f64
.global cxw_rt_open_read
.global cxw_rt_open_write
.global cxw_rt_read
.global cxw_rt_write_fd
.global cxw_rt_close
.global cxw_rt_load_u8
.global cxw_rt_store_u8
.global cxw_rt_load_i64
.global cxw_rt_store_i64
.global cxw_rt_memcpy
.global cxw_rt_strlen
.global cxw_rt_streq
.global cxw_rt_buf_append_byte
.global cxw_rt_buf_append_cstr
.global cxw_rt_buf_append_i64
.global cxw_rt_load_f64
.global cxw_rt_store_f64
.global cxw_rt_f64_sqrt
.global cxw_rt_f64_to_bits
.global cxw_rt_bits_to_f64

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
    lea 31(%rsp), %rsi
    mov %rdi, %rax
    xor %r8d, %r8d
    test %rax, %rax
    jns .Lpi_conv_start
    mov $1, %r8d
    neg %rax
.Lpi_conv_start:
    xor %rcx, %rcx
    mov $10, %r9
.Lpi_loop:
    xor %rdx, %rdx
    div %r9
    add $48, %dl
    mov %dl, (%rsi)
    dec %rsi
    inc %rcx
    test %rax, %rax
    jnz .Lpi_loop
    test %r8d, %r8d
    jz .Lpi_emit
    movb $45, (%rsi)
    dec %rsi
    inc %rcx
.Lpi_emit:
    inc %rsi
    mov %rcx, %rdx
    mov $1, %rdi
    mov $1, %rax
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

# cxw_rt_open_read(path: *const u8) -> fd (or negative errno)
# SYS_openat(AT_FDCWD=-100, path, O_RDONLY=0, mode=0)
cxw_rt_open_read:
    mov %rdi, %rsi
    mov $-100, %rdi
    xor %rdx, %rdx
    xor %r10, %r10
    mov $257, %rax          # SYS_openat
    syscall
    ret

# cxw_rt_open_write(path: *const u8) -> fd (or negative errno)
# SYS_openat(AT_FDCWD=-100, path, O_WRONLY|O_CREAT|O_TRUNC=0x241, mode=0644=420)
cxw_rt_open_write:
    mov %rdi, %rsi
    mov $-100, %rdi
    mov $0x241, %rdx
    mov $420, %r10
    mov $257, %rax          # SYS_openat
    syscall
    ret

# cxw_rt_read(fd: i64, buf: *mut u8, count: i64) -> bytes_read
cxw_rt_read:
    mov $0, %rax            # SYS_read
    syscall
    ret

# cxw_rt_write_fd(fd: i64, buf: *const u8, count: i64) -> bytes_written
cxw_rt_write_fd:
    mov $1, %rax            # SYS_write
    syscall
    ret

# cxw_rt_close(fd: i64) -> status
cxw_rt_close:
    mov $3, %rax            # SYS_close
    syscall
    ret

# cxw_rt_load_u8(ptr: *const u8, idx: i64) -> i64 (0..255)
cxw_rt_load_u8:
    movzbq (%rdi, %rsi, 1), %rax
    ret

# cxw_rt_store_u8(ptr: *mut u8, idx: i64, val: i64) -> void
cxw_rt_store_u8:
    mov %dl, (%rdi, %rsi, 1)
    ret

# cxw_rt_strlen(cstr: *const u8) -> i64
cxw_rt_strlen:
    test %rdi, %rdi
    jz .Lsl_zero
    xor %rax, %rax
.Lsl_loop:
    cmpb $0, (%rdi, %rax, 1)
    je .Lsl_done
    inc %rax
    jmp .Lsl_loop
.Lsl_zero:
    xor %rax, %rax
.Lsl_done:
    ret

# cxw_rt_streq(a: *const u8, b: *const u8) -> bool (0 or 1)
cxw_rt_streq:
    test %rdi, %rdi
    jz .Lsq_check_null
    test %rsi, %rsi
    jz .Lsq_false
.Lsq_loop:
    movzbq (%rdi), %rax
    movzbq (%rsi), %rcx
    cmp %cl, %al
    jne .Lsq_false
    test %al, %al
    jz .Lsq_true
    inc %rdi
    inc %rsi
    jmp .Lsq_loop
.Lsq_check_null:
    test %rsi, %rsi
    jz .Lsq_true
.Lsq_false:
    xor %rax, %rax
    ret
.Lsq_true:
    mov $1, %rax
    ret

# cxw_rt_buf_append_byte(buf: *mut u8, len: i64, byte_val: i64) -> new_len
cxw_rt_buf_append_byte:
    mov %dl, (%rdi, %rsi, 1)
    lea 1(%rsi), %rax
    ret

# cxw_rt_buf_append_cstr(buf: *mut u8, len: i64, cstr: *const u8) -> new_len
cxw_rt_buf_append_cstr:
    mov %rsi, %rax
    test %rdx, %rdx
    jz .Lbac_done
.Lbac_loop:
    movzbq (%rdx), %rcx
    test %cl, %cl
    jz .Lbac_done
    mov %cl, (%rdi, %rax, 1)
    inc %rax
    inc %rdx
    jmp .Lbac_loop
.Lbac_done:
    ret

# cxw_rt_buf_append_i64(buf: *mut u8, len: i64, val: i64) -> new_len
cxw_rt_buf_append_i64:
    sub $32, %rsp
    mov %rdi, %r10          # save buf
    mov %rsi, %r11          # save len
    lea 31(%rsp), %rsi
    mov %rdx, %rax
    xor %r8d, %r8d
    test %rax, %rax
    jns .Lbai_start
    mov $1, %r8d
    neg %rax
.Lbai_start:
    xor %rcx, %rcx
    mov $10, %r9
.Lbai_loop:
    xor %rdx, %rdx
    div %r9
    add $48, %dl
    mov %dl, (%rsi)
    dec %rsi
    inc %rcx
    test %rax, %rax
    jnz .Lbai_loop
    test %r8d, %r8d
    jz .Lbai_copy_prep
    movb $45, (%rsi)
    dec %rsi
    inc %rcx
.Lbai_copy_prep:
    inc %rsi                # start of digits
.Lbai_copy:
    test %rcx, %rcx
    jz .Lbai_done
    movzbq (%rsi), %rax
    mov %al, (%r10, %r11, 1)
    inc %rsi
    inc %r11
    dec %rcx
    jmp .Lbai_copy
.Lbai_done:
    mov %r11, %rax
    add $32, %rsp
    ret

# cxw_rt_load_i64(ptr: *const i64, idx: i64) -> i64
cxw_rt_load_i64:
    mov (%rdi, %rsi, 8), %rax
    ret

# cxw_rt_store_i64(ptr: *mut i64, idx: i64, val: i64) -> void
cxw_rt_store_i64:
    mov %rdx, (%rdi, %rsi, 8)
    ret

# cxw_rt_load_f64(ptr: *const f64, idx: i64) -> f64 in %xmm0
cxw_rt_load_f64:
    movsd (%rdi, %rsi, 8), %xmm0
    ret

# cxw_rt_store_f64(ptr: *mut f64, idx: i64, val: f64 in %xmm0) -> void
cxw_rt_store_f64:
    movsd %xmm0, (%rdi, %rsi, 8)
    ret

# cxw_rt_f64_sqrt(x: f64 in %xmm0) -> f64 in %xmm0
cxw_rt_f64_sqrt:
    sqrtsd %xmm0, %xmm0
    ret

# cxw_rt_f64_to_bits(x: f64 in %xmm0) -> i64 in %rax
cxw_rt_f64_to_bits:
    movq %xmm0, %rax
    ret

# cxw_rt_bits_to_f64(bits: i64 in %rdi) -> f64 in %xmm0
cxw_rt_bits_to_f64:
    movq %rdi, %xmm0
    ret

# cxw_rt_memcpy(dst: *mut u8, src: *const u8, len: i64) -> void
cxw_rt_memcpy:
    test %rdx, %rdx
    jle .Lmc_done
    mov %rdx, %rcx
    rep movsb
.Lmc_done:
    ret

# cxw_rt_println_f64(val: f64 in %xmm0) -> void
# Pure SSE2 + Linux SYS_write formatting (sign + int_part + '.' + 6 fractional digits).
cxw_rt_println_f64:
    push %rbx
    sub $32, %rsp
    movq %xmm0, %rax
    # Check NaN / Inf: exponent bits [62:52] == 0x7ff
    mov %rax, %rcx
    shr $52, %rcx
    and $0x7ff, %rcx
    cmp $0x7ff, %rcx
    jne .Lpf_finite
    # Check mantissa bits [51:0]
    movabs $0x000fffffffffffff, %rdx
    test %rdx, %rax
    jnz .Lpf_nan
    test %rax, %rax
    js .Lpf_neg_inf
    lea .Lstr_inf(%rip), %rdi
    call cxw_rt_println_text
    jmp .Lpf_exit
.Lpf_neg_inf:
    lea .Lstr_neg_inf(%rip), %rdi
    call cxw_rt_println_text
    jmp .Lpf_exit
.Lpf_nan:
    lea .Lstr_nan(%rip), %rdi
    call cxw_rt_println_text
    jmp .Lpf_exit
.Lpf_finite:
    # Handle sign bit (including -0.0)
    test %rax, %rax
    jns .Lpf_pos
    movb $45, (%rsp)        # '-'
    mov %rsp, %rsi
    mov $1, %rdi
    mov $1, %rdx
    mov $1, %rax
    movq %xmm0, 16(%rsp)    # save original bits
    syscall
    movq 16(%rsp), %rax
    movabs $0x7fffffffffffffff, %rcx
    and %rcx, %rax
    movq %rax, %xmm0
.Lpf_pos:
    # %xmm0 is now >= 0.0
    cvttsd2si %xmm0, %rbx   # int_part (truncated)
    cvtsi2sd %rbx, %xmm1
    subsd %xmm1, %xmm0      # frac_part in [0, 1)
    mulsd .Lf_million(%rip), %xmm0
    addsd .Lf_half(%rip), %xmm0
    cvttsd2si %xmm0, %r8    # rounded 6-digit fraction
    cmp $1000000, %r8
    jl .Lpf_no_carry
    sub $1000000, %r8
    inc %rbx
.Lpf_no_carry:
    mov %r8, 24(%rsp)       # save frac across call
    mov %rbx, %rdi
    call cxw_rt_print_i64
    # Format ".dddddd\n" into (%rsp)
    movb $46, 0(%rsp)       # '.'
    mov 24(%rsp), %rax
    mov $6, %rcx
    mov $10, %r9
.Lpf_frac_loop:
    xor %rdx, %rdx
    div %r9
    add $48, %dl
    mov %dl, 0(%rsp, %rcx, 1)
    dec %rcx
    jnz .Lpf_frac_loop
    movb $10, 7(%rsp)       # '\n'
    mov %rsp, %rsi
    mov $1, %rdi
    mov $8, %rdx
    mov $1, %rax
    syscall
.Lpf_exit:
    add $32, %rsp
    pop %rbx
    ret

.section .rodata
.align 8
.Lf_million:
    .double 1000000.0
.Lf_half:
    .double 0.5
.Lstr_true:
    .asciz "true"
.Lstr_false:
    .asciz "false"
.Lstr_nan:
    .asciz "NaN"
.Lstr_inf:
    .asciz "inf"
.Lstr_neg_inf:
    .asciz "-inf"

.section .note.GNU-stack,"",@progbits
