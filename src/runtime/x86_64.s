# Linux x86-64. A nonempty buffer owns one private anonymous mapping.
# The caller distinguishes an empty success from a null failure by count.
.intel_syntax noprefix
.text
.global spy_rt_allocate
spy_rt_allocate:
    test edi, edi
    jle .Lempty
    cmp edi, esi
    jg .Lempty
    mov esi, edi
    shl rsi, 2
    xor edi, edi
    mov edx, 3
    mov r10d, 34
    mov r8, -1
    xor r9d, r9d
    mov eax, 9
    syscall
    cmp rax, -4095
    jae .Lempty
    ret
.Lempty:
    xor eax, eax
    ret

.global spy_rt_release
spy_rt_release:
    test esi, esi
    jz .Ldone
    mov esi, esi
    shl rsi, 2
    mov eax, 11
    syscall
.Ldone:
    ret
