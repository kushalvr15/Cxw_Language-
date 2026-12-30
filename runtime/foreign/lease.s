.data
.align 8
cxw_active_leases:
    .quad 0

.text
.global cxw_rt_lease_acquire
.global cxw_rt_lease_release
.global cxw_rt_active_leases

# cxw_rt_lease_acquire(resource: i64) -> i64
cxw_rt_lease_acquire:
    lock incq cxw_active_leases(%rip)
    mov %rdi, %rax
    ret

# cxw_rt_lease_release(lease: i64) -> void
cxw_rt_lease_release:
    lock decq cxw_active_leases(%rip)
    ret

# cxw_rt_active_leases() -> i64
cxw_rt_active_leases:
    mov cxw_active_leases(%rip), %rax
    ret

.section .note.GNU-stack,"",@progbits
