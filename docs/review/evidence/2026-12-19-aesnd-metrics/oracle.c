#include <inttypes.h>
#include <stdio.h>
#include <string.h>
#include "tuxedo/ppc/clock.h"
int main(void) {
    const uint64_t ticks[] = {0, 20, 40, 41, 60, 61, 60750,
        81000, 121500, 1019215933, 679477289, 260919263232,
        173946175488, UINT64_MAX / 4 + 1, UINT64_MAX / 2 + 1, UINT64_MAX};
    for (size_t i = 0; i < sizeof(ticks) / sizeof(ticks[0]); i++) {
        u64 micros = PPCTicksToUs(ticks[i]);
        u32 time = micros;
        float usage = (micros * 100) / 2000.0f;
        u32 usage_bits;
        memcpy(&usage_bits, &usage, sizeof(usage_bits));
        printf("%" PRIu64 " %" PRIu64 " %" PRIu32 " %08" PRIx32 "\n", ticks[i], micros, time, usage_bits);
    }
}
