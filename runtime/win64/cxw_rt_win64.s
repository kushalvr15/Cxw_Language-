# CXW Freestanding Windows x86-64 Runtime (zero CRT, zero Rust runtime).
# Calling convention: Microsoft x64 ABI (rcx, rdx, r8, r9 / xmm0..xmm3, 32B shadow space).
# Links solely against kernel32.dll (GetStdHandle, WriteFile, VirtualAlloc, VirtualFree, ExitProcess).

.data
.Lnl:
    .ascii "\n"

.text
.global mainCRTStartup
.global cxw_rt_exit
.global cxw_rt_pow_i64
.global cxw_rt_heap_alloc
.global cxw_rt_heap_free
.global cxw_rt_print_text
.global cxw_rt_println_text
.global cxw_rt_f64_sqrt
.global cxw_rt_f64_to_bits
.global cxw_rt_bits_to_f64
.global cxw_rt_load_i64
.global cxw_rt_store_i64
.global cxw_rt_load_f64
.global cxw_rt_store_f64
.global cxw_rt_load_u8
.global cxw_rt_store_u8

.extern cxw_main
.extern GetStdHandle
.extern WriteFile
.extern VirtualAlloc
.extern VirtualFree
.extern ExitProcess

mainCRTStartup:
    sub $40, %rsp           # 32B shadow space + 8B alignment
    call cxw_main
    mov %eax, %ecx
    call ExitProcess

cxw_rt_exit:
    sub $40, %rsp
    call ExitProcess

cxw_rt_pow_i64:
    mov $1, %rax
    test %rdx, %rdx
    jle .Lwpow_done
.Lwpow_loop:
    test $1, %rdx
    jz .Lwpow_skip
    imul %rcx, %rax
.Lwpow_skip:
    imul %rcx, %rcx
    shr $1, %rdx
    jnz .Lwpow_loop
.Lwpow_done:
    ret

# VirtualAlloc(NULL, size, MEM_COMMIT|MEM_RESERVE=0x3000, PAGE_READWRITE=4)
cxw_rt_heap_alloc:
    sub $40, %rsp
    mov %rcx, %rdx          # dwSize
    xor %rcx, %rcx          # lpAddress = NULL
    mov $0x3000, %r8d       # MEM_COMMIT | MEM_RESERVE
    mov $4, %r9d            # PAGE_READWRITE
    call VirtualAlloc
    add $40, %rsp
    ret

# VirtualFree(ptr, 0, MEM_RELEASE=0x8000)
cxw_rt_heap_free:
    test %rcx, %rcx
    jz .Lwfree_done
    sub $40, %rsp
    xor %rdx, %rdx
    mov $0x8000, %r8d       # MEM_RELEASE
    call VirtualFree
    add $40, %rsp
.Lwfree_done:
    ret

cxw_rt_print_text:
    push %rbx
    push %r12
    sub $56, %rsp           # 32B shadow + 8B lpOverlapped(32) + 8B written(40) + 8B pad (16B aligned!)
    mov %rcx, %rbx          # save str ptr
    xor %r12d, %r12d        # len = 0
.Lwslen:
    cmpb $0, (%rbx, %r12)
    je .Lwslen_done
    inc %r12
    jmp .Lwslen
.Lwslen_done:
    mov $-11, %ecx          # STD_OUTPUT_HANDLE
    call GetStdHandle
    mov %rax, %rcx          # hFile
    mov %rbx, %rdx          # lpBuffer
    mov %r12d, %r8d         # nNumberOfBytesToWrite
    lea 40(%rsp), %r9       # lpNumberOfBytesWritten (40(%rsp), non-overlapping)
    movq $0, 32(%rsp)       # lpOverlapped = NULL (32(%rsp), 5th Win64 arg)
    call WriteFile
    add $56, %rsp
    pop %r12
    pop %rbx
    ret

cxw_rt_println_text:
    sub $40, %rsp
    call cxw_rt_print_text
    lea .Lnl(%rip), %rcx
    call cxw_rt_print_text
    add $40, %rsp
    ret

cxw_rt_f64_sqrt:
    sqrtsd %xmm0, %xmm0
    ret

cxw_rt_f64_to_bits:
    movq %xmm0, %rax
    ret

cxw_rt_bits_to_f64:
    movq %rcx, %xmm0
    ret

cxw_rt_load_i64:
    mov (%rcx, %rdx, 8), %rax
    ret

cxw_rt_store_i64:
    mov %r8, (%rcx, %rdx, 8)
    ret

cxw_rt_load_f64:
    movsd (%rcx, %rdx, 8), %xmm0
    ret

cxw_rt_store_f64:
    movsd %xmm2, (%rcx, %rdx, 8)
    ret

cxw_rt_load_u8:
    movzbq (%rcx, %rdx), %rax
    ret

cxw_rt_store_u8:
    mov %r8b, (%rcx, %rdx)
    ret
