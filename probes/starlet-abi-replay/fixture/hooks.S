/* SPDX-License-Identifier: Zlib */
.syntax unified
.arm
.section .text.hooks,"ax",%progbits

/* Hook stand-ins trap if the replay forgot to intercept them. */
.macro hook name
.global \name
.type \name,%function
\name:
    udf #0
.size \name, .-\name
.endm

hook probe_invalidate
hook probe_flush
hook probe_requeue

.section .note.GNU-stack,"",%progbits
