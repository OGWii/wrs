/* SPDX-License-Identifier: Zlib */
#include <stdint.h>

enum { LINE = 32, INPUT_SIZE = 96, REPORT_SIZE = 37 };

_Alignas(LINE) uint8_t probe_input[INPUT_SIZE];
_Alignas(LINE) uint32_t probe_mailbox[2];

extern int32_t probe_connected_ports(const uint8_t *, uint32_t);
extern void probe_invalidate(uintptr_t, uint32_t);
extern void probe_flush(uintptr_t, uint32_t);
extern void probe_requeue(void);

/* Exercise a synthetic IOS completion; neither an IOS nor a cache driver. */
int probe_complete(int32_t result, uint32_t offset)
{
    int status = -1;
    if (result == REPORT_SIZE && offset <= INPUT_SIZE - REPORT_SIZE) {
        const uint8_t *input = probe_input + offset;
        const uintptr_t addr = (uintptr_t)input;
        const uintptr_t first = addr & ~(uintptr_t)(LINE - 1);
        const uintptr_t end = (addr + REPORT_SIZE + LINE - 1) & ~(uintptr_t)(LINE - 1);
        int32_t port_mask;

        probe_invalidate(first, (uint32_t)(end - first));
        port_mask = probe_connected_ports(input, REPORT_SIZE);
        if (port_mask >= 0) {
            probe_mailbox[0] = 0x12003000u | (uint32_t)port_mask;
            probe_mailbox[1] = (uint32_t)result;
            probe_flush((uintptr_t)probe_mailbox, LINE);
            status = 0;
        }
    }
    probe_requeue();
    return status;
}
