// Linux AArch64 mmap and munmap. Widen the count before scaling.
.text
.global spy_rt_allocate
spy_rt_allocate:
    cmp w0, #0
    b.le .Lempty
    cmp w0, w1
    b.gt .Lempty
    ubfiz x1, x0, #2, #32
    mov x0, #0
    mov x2, #3
    mov x3, #34
    mov x4, #-1
    mov x5, #0
    mov x8, #222
    svc #0
    cmn x0, #4095
    b.cs .Lempty
    ret
.Lempty:
    mov x0, #0
    ret

.global spy_rt_release
spy_rt_release:
    cbz w1, .Ldone
    ubfiz x1, x1, #2, #32
    mov x8, #215
    svc #0
.Ldone:
    ret
