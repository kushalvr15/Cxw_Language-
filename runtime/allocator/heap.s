.text
.global cxw_rt_heap_alloc
.global cxw_rt_heap_free

# Owned heap allocator backed by Linux mmap/munmap with 16-byte size header.

# cxw_rt_heap_alloc(bytes: u64) -> ptr
cxw_rt_heap_alloc:
    add $16, %rdi
    add $4095, %rdi
    and $-4096, %rdi
    push %rdi               # save mapped size

    mov %rdi, %rsi
    xor %rdi, %rdi
    mov $3, %rdx            # PROT_READ | PROT_WRITE
    mov $0x22, %r10         # MAP_PRIVATE | MAP_ANONYMOUS
    mov $-1, %r8
    xor %r9, %r9
    mov $9, %rax            # SYS_mmap
    syscall

    pop %rcx
    cmp $-4095, %rax
    jae .Lheap_oom
    mov %rcx, 0(%rax)       # store mapped size at header
    add $16, %rax           # return user pointer
    ret

# cxw_rt_heap_free(ptr: ptr) -> void
cxw_rt_heap_free:
    test %rdi, %rdi
    jz .Lheap_free_done
    sub $16, %rdi
    mov 0(%rdi), %rsi
    mov $11, %rax           # SYS_munmap
    syscall
.Lheap_free_done:
    ret

.Lheap_oom:
    mov $137, %rdi
    mov $60, %rax
    syscall

.section .note.GNU-stack,"",@progbits
