#include <stdint.h>
#include <stdio.h>
#define SAMPLES_TO_NIBBLES(x)       ((((x) / 14) * 16) + ((x) % 14) + 2)
int main(void) {
    const uint32_t a[] = {0x4200u, 0x10004000u};
    for (unsigned platform = 0; platform < 2; ++platform) {
        const uint32_t base = a[platform] << 1;
        printf("%08x start13=%08x loopStart14=%08x loopLast26=%08x C_full14=%08x Rust_last14=%08x C_full15=%08x Rust_last15=%08x\n",
               base, base + SAMPLES_TO_NIBBLES(13u), base + SAMPLES_TO_NIBBLES(14u),
               base + SAMPLES_TO_NIBBLES(26u), base + SAMPLES_TO_NIBBLES(14u),
               base + SAMPLES_TO_NIBBLES(13u), base + SAMPLES_TO_NIBBLES(15u),
               base + SAMPLES_TO_NIBBLES(14u));
    }
}
