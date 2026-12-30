.text
.global cxw_rt_arena_enter
.global cxw_rt_arena_alloc
.global cxw_rt_arena_reset

# Scoped bump-pointer arena backed by Linux mmap/munmap.
# Header layout at base:
#   [base + 0]  = total mapped capacity (bytes, page-aligned)
#   [base + 8]  = current bump offset (starts at 24)
#   [base + 16] = arena_id (u64)

# cxw_rt_arena_enter(requested_bytes: u64, arena_id: u64) -> handle (ptr)
cxw_rt_arena_enter:
    push %r12
    mov %rsi, %r12          # save arena_id
    # Ensure at least 4096 bytes and include 24-byte header
    add $24, %rdi
    cmp $4096, %rdi
    jge .Larena_align
    mov $4096, %rdi
.Larena_align:
    add $4095, %rdi
    and $-4096, %rdi        # page-aligned total capacity
    push %rdi               # save capacity

    # mmap(NULL, len=rdi, PROT_READ|PROT_WRITE=3, MAP_PRIVATE|MAP_ANONYMOUS=0x22, fd=-1, off=0)
    mov %rdi, %rsi          # length
    xor %rdi, %rdi          # addr = NULL
    mov $3, %rdx            # PROT_READ | PROT_WRITE
    mov $0x22, %r10         # MAP_PRIVATE | MAP_ANONYMOUS
    mov $-1, %r8            # fd = -1
    xor %r9, %r9            # offset = 0
    mov $9, %rax            # SYS_mmap
    syscall

    pop %rcx                # restore capacity
    cmp $-4095, %rax
    jae .Larena_oom
    mov %rcx, 0(%rax)       # header.capacity
    movq $24, 8(%rax)       # header.cursor = 24
    mov %r12, 16(%rax)      # header.arena_id
    pop %r12
    ret

# cxw_rt_arena_alloc(handle: ptr, size: u64) -> ptr
cxw_rt_arena_alloc:
    test %rdi, %rdi
    jz .Larena_oom
    add $7, %rsi
    and $-8, %rsi           # 8-byte alignment
    mov 8(%rdi), %rax       # current cursor
    mov %rax, %rcx
    add %rsi, %rcx          # next cursor
    cmp 0(%rdi), %rcx       # compare with capacity
    ja .Larena_oom
    mov %rcx, 8(%rdi)       # store updated cursor
    add %rdi, %rax          # return handle + old cursor
    ret

# cxw_rt_arena_reset(handle: ptr) -> void
cxw_rt_arena_reset:
    test %rdi, %rdi
    jz .Larena_reset_done
    mov 0(%rdi), %rsi       # capacity
    mov $11, %rax           # SYS_munmap
    syscall
.Larena_reset_done:
    ret

.Larena_oom:
    mov $137, %rdi          # exit 137 on arena OOM
    mov $60, %rax           # SYS_exit
    syscall

.section .note.GNU-stack,"",@progbits
