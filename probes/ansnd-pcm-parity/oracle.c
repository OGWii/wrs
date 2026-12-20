/* Native libansnd control for the three-bank ANSND PCM comparison. */
#include <gccore.h>
#include <ogc/irq.h>
#include <ogc/lwp_watchdog.h>
#if defined(HW_DOL)
#include <ogc/aram.h>
#include <ogc/arqueue.h>
#endif
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include "ansndlib.h"

#ifndef ANSND_TEST_SOURCE_RATE
#define ANSND_TEST_SOURCE_RATE 48000
#endif
#if ANSND_TEST_SOURCE_RATE != 24000 && ANSND_TEST_SOURCE_RATE != 32000 && ANSND_TEST_SOURCE_RATE != 48000 && ANSND_TEST_SOURCE_RATE != 96000
#error "ANSND_TEST_SOURCE_RATE must be 24000, 32000, 48000, or 96000"
#endif
#ifndef ANSND_TEST_PROFILE
#define ANSND_TEST_PROFILE 0
#endif
#if ANSND_TEST_PROFILE < 0 || ANSND_TEST_PROFILE > 24
#error "ANSND_TEST_PROFILE must be 0 (single), 1 (clip), 2 (order-a), 3 (order-b), 4 (gains), 5 (loop), 6 (loop-exit), 7 (adpcm), 8 (adpcm-end), 9 (adpcm-stream), 10 (adpcm-starve), 11 (adpcm-restart), 12 (adpcm-loop), 13 (adpcm-loop-exit), 14 (adpcm-half-rate), 15 (adpcm-half-rate-end), 16 (pcm-32k), 17 (pcm-96k), 18 (pcm-stereo), 19 (pcm-mono8), 20 (pcm-stereo8), 21 (pcm-delay), 22 (pcm-delay-long), 23 (pcm-pause), or 24 (pcm-live-gain)"
#endif
#if (ANSND_TEST_PROFILE == 16) != (ANSND_TEST_SOURCE_RATE == 32000)
#error "The 32000 Hz source is required and only supported by pcm-32k"
#endif
#if (ANSND_TEST_PROFILE == 17) != (ANSND_TEST_SOURCE_RATE == 96000)
#error "The 96000 Hz source is required and only supported by pcm-96k"
#endif
#if ANSND_TEST_PROFILE >= 21 && ANSND_TEST_SOURCE_RATE != 48000
#error "These PCM profiles require a 48000 Hz source"
#endif
#if ANSND_TEST_PROFILE == 20 && ANSND_TEST_SOURCE_RATE != 48000
#error "The pcm-stereo8 profile requires a 48000 Hz source"
#endif
#if ANSND_TEST_PROFILE == 19 && ANSND_TEST_SOURCE_RATE != 48000
#error "The pcm-mono8 profile requires a 48000 Hz source"
#endif
#if ANSND_TEST_PROFILE == 18 && ANSND_TEST_SOURCE_RATE != 48000
#error "The pcm-stereo profile requires a 48000 Hz source"
#endif
#if ANSND_TEST_PROFILE >= 14 && ANSND_TEST_PROFILE <= 15 && ANSND_TEST_SOURCE_RATE != 24000
#error "The ADPCM-half-rate profile requires a 24000 Hz source"
#endif
#if ANSND_TEST_PROFILE > 0 && ANSND_TEST_PROFILE < 14 && ANSND_TEST_SOURCE_RATE != 48000
#if ANSND_TEST_PROFILE == 5 || ANSND_TEST_PROFILE == 6
#error "The loop profiles require a 48000 Hz source"
#elif ANSND_TEST_PROFILE == 7
#error "The ADPCM profile requires a 48000 Hz source"
#elif ANSND_TEST_PROFILE == 13
#error "The ADPCM-loop-exit profile requires a 48000 Hz source"
#elif ANSND_TEST_PROFILE == 12
#error "The ADPCM-loop profile requires a 48000 Hz source"
#elif ANSND_TEST_PROFILE == 11
#error "The ADPCM-restart profile requires a 48000 Hz source"
#elif ANSND_TEST_PROFILE == 10
#error "The ADPCM-starve profile requires a 48000 Hz source"
#elif ANSND_TEST_PROFILE == 9
#error "The ADPCM-stream profile requires a 48000 Hz source"
#elif ANSND_TEST_PROFILE == 8
#error "The ADPCM-end profile requires a 48000 Hz source"
#else
#error "The multivoice profiles require a 48000 Hz source"
#endif
#endif

enum {
    FRAME_COUNT = 1536,
    ADPCM_BLOCK_BYTES = 8,
    ADPCM_BLOCK_SAMPLES = 14,
    ADPCM_BLOCKS = ANSND_TEST_PROFILE == 15 ? 18 :
                   ANSND_TEST_PROFILE >= 12 && ANSND_TEST_PROFILE <= 13 ? 8 :
                   ANSND_TEST_PROFILE >= 8 && ANSND_TEST_PROFILE <= 11 ? 36 : 96,
    REFILL_BLOCKS = ANSND_TEST_PROFILE == 11 ? 24 : 40,
    ADPCM_GUARD_BLOCKS = 4,
    ADPCM_DMA_PAD_BLOCKS = ANSND_TEST_PROFILE == 15 ? 2 : 0,
    SINGLE = 0,
    CLIP = 1,
    ORDER_A = 2,
    ORDER_B = 3,
    GAINS = 4,
    LOOP = 5,
    LOOP_EXIT = 6,
    ADPCM_END = 8,
    ADPCM_STREAM = 9,
    ADPCM_STARVE = 10,
    ADPCM_LOOP_EXIT = 13,
    LOOPING = ANSND_TEST_PROFILE == LOOP || ANSND_TEST_PROFILE == LOOP_EXIT,
    LOGICAL_FRAMES = ANSND_TEST_PROFILE == LOOP_EXIT ? 458 : FRAME_COUNT,
    MULTIVOICE = ANSND_TEST_PROFILE >= CLIP && ANSND_TEST_PROFILE <= GAINS,
    DELAY_US = ANSND_TEST_PROFILE == 22 ? 12500 : 2500,
    VOICE_COUNT = ANSND_TEST_PROFILE >= 21 ? 2 : !MULTIVOICE ? 1 :
                  ANSND_TEST_PROFILE == ORDER_A || ANSND_TEST_PROFILE == ORDER_B ? 3 : 2,
    PCM_CHANNELS = ANSND_TEST_PROFILE == 18 || ANSND_TEST_PROFILE == 20 ? 2 : 1,
    SAMPLE_VARIANTS = ANSND_TEST_PROFILE >= 21 ? 2 : ANSND_TEST_PROFILE >= ORDER_A && ANSND_TEST_PROFILE <= GAINS ? 2 : 1,
    BANK_BYTES = 960,
    BANK_COUNT = ANSND_TEST_PROFILE == 24 ? 5 : ANSND_TEST_PROFILE == 23 ? 6 : ANSND_TEST_PROFILE == 22 ? 4 : ANSND_TEST_PROFILE == 11 ? 10 :
                 ANSND_TEST_PROFILE == LOOP_EXIT || ANSND_TEST_PROFILE == ADPCM_STARVE ||
                 ANSND_TEST_PROFILE == ADPCM_LOOP_EXIT ? 5 :
                 ANSND_TEST_PROFILE == ADPCM_END || ANSND_TEST_PROFILE == 15 ? 4 : 3,
    BANK_POINTER_COUNT = 3,
    MARKER = 0x50434d42,
    WAIT_MS = 2000,
};
enum {
    META_MARKER,
    META_STATUS,
    META_LEADING_ZERO,
    META_CAPTURED,
    META_FIRST_POINTER,
    META_SOURCE_RATE = 7,
    META_PROFILE,
    META_EXIT_COMMANDS,
    META_FINISHED_EVENTS,
    META_EXIT_BANK,
    META_EXIT_POINTER_4,
    META_EXIT_POINTER_5,
    META_ADPCM_FINISHED_EVENTS = 9,
    META_ADPCM_FINISHED_BANK_COUNT,
    META_ADPCM_POINTER_4,
    META_STARVE_PRE_INVITATIONS = 9,
    META_STARVE_FINISHED,
    META_STARVE_AVAILABLE,
    META_STARVE_POST_INVITATIONS,
    META_STARVE_OFFERS,
    META_STARVE_POINTER_4,
    META_STARVE_POINTER_5,
    META_STARVE_FINISH_BANK_COUNT,
    META_RESTART_FINISHED = 9,
    META_RESTART_COMMANDS,
    META_RESTART_COMMAND_BANK,
    META_RESTART_FINISH_A_BANK,
    META_RESTART_FINISH_B_BANK,
    META_RESTART_ALLOCATIONS,
    META_RESTART_POINTER_4,
    META_LOOP_FINISHED = 9,
    META_REQUESTED_DELAY = 9,
    META_DELAY_POINTER_4 = 10,
    META_PAUSE_POINTER_4 = 9,
    META_PAUSE_COMMANDS = 12,
    META_RESUME_COMMANDS,
    META_PAUSE_ORDINAL,
    META_RESUME_ORDINAL,
    META_LIVE_GAIN_POINTER_4 = 9,
    META_LIVE_GAIN_COMMANDS = 11,
    META_LIVE_GAIN_ORDINAL,
    META_WORDS = ANSND_TEST_PROFILE == 24 ? META_LIVE_GAIN_ORDINAL + 1 : ANSND_TEST_PROFILE == 23 ? META_RESUME_ORDINAL + 1 : ANSND_TEST_PROFILE == 22 ? META_DELAY_POINTER_4 + 1 : ANSND_TEST_PROFILE >= 21 ? META_REQUESTED_DELAY + 1 : ANSND_TEST_PROFILE == 12 ? META_LOOP_FINISHED + 1 :
                 ANSND_TEST_PROFILE == 11 ? META_RESTART_POINTER_4 + 7 : ANSND_TEST_PROFILE == ADPCM_STARVE ? META_STARVE_FINISH_BANK_COUNT + 1 : ANSND_TEST_PROFILE == LOOP_EXIT || ANSND_TEST_PROFILE == ADPCM_LOOP_EXIT ? META_EXIT_POINTER_5 + 1 :
                 ANSND_TEST_PROFILE == ADPCM_END || ANSND_TEST_PROFILE == 15 ? META_ADPCM_POINTER_4 + 1 :
                 ANSND_TEST_PROFILE == ADPCM_STREAM ? 10 : META_PROFILE + 1,
    META_ADPCM_REFILL_OFFERED = 9,
};

_Alignas(32) unsigned char PCM_BANKS[BANK_COUNT][BANK_BYTES];
_Alignas(32) volatile uint32_t PCM_META[META_WORDS];
#if ANSND_TEST_PROFILE >= 7 && ANSND_TEST_PROFILE <= 15
static _Alignas(32) uint8_t samples[ADPCM_BLOCKS + ADPCM_GUARD_BLOCKS + ADPCM_DMA_PAD_BLOCKS][ADPCM_BLOCK_BYTES];
#elif ANSND_TEST_PROFILE == 19 || ANSND_TEST_PROFILE == 20
static _Alignas(32) int8_t samples[1][FRAME_COUNT * PCM_CHANNELS];
#else
static _Alignas(32) int16_t samples[SAMPLE_VARIANTS][FRAME_COUNT * PCM_CHANNELS];
#endif

#if ANSND_TEST_PROFILE >= 9 && ANSND_TEST_PROFILE <= 11
static _Alignas(32) uint8_t refill_samples[REFILL_BLOCKS + ADPCM_GUARD_BLOCKS][ADPCM_BLOCK_BYTES];
static u32 refill_address;
#endif

#if ANSND_TEST_PROFILE == 9 || ANSND_TEST_PROFILE == 10
static void offer_refill(void *context, ansnd_adpcm_data_buffer_t *buffer)
{
    (void)context;
#if ANSND_TEST_PROFILE == 10
    if (PCM_META[META_STARVE_AVAILABLE] == 0) {
        ++PCM_META[META_STARVE_PRE_INVITATIONS];
        return;
    }
    ++PCM_META[META_STARVE_POST_INVITATIONS];
    const unsigned int offer_count_index = META_STARVE_OFFERS;
#else
    const unsigned int offer_count_index = META_ADPCM_REFILL_OFFERED;
#endif
    if (PCM_META[offer_count_index] != 0) {
        return;
    }
    buffer->data_ptr = refill_address;
    buffer->sample_count = REFILL_BLOCKS * ADPCM_BLOCK_SAMPLES;
    buffer->predictor_scale = 0x14;
    buffer->sample_history_1 = 1024;
    buffer->sample_history_2 = (u16)-2048;
    ++PCM_META[offer_count_index];
}
#endif

#if defined(HW_DOL)
static u32 aram_allocations[ANSND_TEST_PROFILE >= ADPCM_STREAM && ANSND_TEST_PROFILE <= 11 ? 2 : 1];
static ARQRequest aram_request;
static volatile unsigned int aram_done;

static void aram_complete(ARQRequest *request)
{
    if (request == &aram_request) {
        aram_done = 1;
    }
}
#endif

__attribute__((noinline, used, noreturn))
void pcm_complete(void)
{
    // The Wii SDK marks its power event for the owner thread to handle.
    // The debugger has already read the result when the host sends it.
    while (SYS_MainLoop()) {
        usleep(10000);
    }
    exit(0);
}

static __attribute__((noreturn)) void finish(uint32_t status)
{
    PCM_META[META_STATUS] = status;
    PCM_META[META_SOURCE_RATE] = ANSND_TEST_SOURCE_RATE;
    PCM_META[META_PROFILE] = ANSND_TEST_PROFILE;
#if ANSND_TEST_PROFILE == 21 || ANSND_TEST_PROFILE == 22
    PCM_META[META_REQUESTED_DELAY] = DELAY_US;
#endif
    PCM_META[META_MARKER] = MARKER;
    DCFlushRange(PCM_BANKS, sizeof PCM_BANKS);
    DCFlushRange((void *)PCM_META, sizeof PCM_META);
    pcm_complete();
}

static uint32_t failure(uint32_t stage, int code)
{
    return (stage << 16) | ((uint32_t)code & 0xffff);
}

static int timed_out(u64 start)
{
    return ticks_to_millisecs(gettime() - start) >= WAIT_MS;
}

#if ANSND_TEST_PROFILE == 6 || ANSND_TEST_PROFILE == 8 || ANSND_TEST_PROFILE == 10 || ANSND_TEST_PROFILE == 11 || ANSND_TEST_PROFILE == 12 || ANSND_TEST_PROFILE == 13 || ANSND_TEST_PROFILE == 15
static void record_voice_state(void *context, s32 state)
{
    (void)context;
    if (state == ANSND_VOICE_STATE_FINISHED) {
#if ANSND_TEST_PROFILE == 12
        ++PCM_META[META_LOOP_FINISHED];
#elif ANSND_TEST_PROFILE == 11
        unsigned int epoch = PCM_META[META_RESTART_COMMANDS];
        PCM_META[META_RESTART_FINISH_A_BANK + epoch] = PCM_META[META_CAPTURED];
        ++PCM_META[META_RESTART_FINISHED];
#elif ANSND_TEST_PROFILE == 10
        ++PCM_META[META_STARVE_FINISHED];
        if (PCM_META[META_STARVE_AVAILABLE] == 0) {
            PCM_META[META_STARVE_FINISH_BANK_COUNT] = PCM_META[META_CAPTURED];
            ++PCM_META[META_STARVE_AVAILABLE];
        }
#elif ANSND_TEST_PROFILE == 8 || ANSND_TEST_PROFILE == 15
        PCM_META[META_ADPCM_FINISHED_BANK_COUNT] = PCM_META[META_CAPTURED];
        ++PCM_META[META_ADPCM_FINISHED_EVENTS];
#else
        ++PCM_META[META_FINISHED_EVENTS];
#endif
    }
}
#endif

#if defined(HW_DOL)
static u32 stage_aram(u32 physical, u32 bytes)
{
    u32 aram_address = AR_Alloc(bytes);
    if (aram_address < AR_GetBaseAddress() || aram_address >= AR_GetSize() ||
        bytes > AR_GetSize() - aram_address) {
        finish(failure(2, 1));
    }
    aram_done = 0;
    ARQ_PostRequestAsync(&aram_request, 0, ARQ_MRAMTOARAM, ARQ_PRIO_HI,
                         aram_address, physical, bytes, aram_complete);
    u64 aram_start = gettime();
    while (!aram_done) {
        if (timed_out(aram_start)) {
            finish(failure(2, 2));
        }
        usleep(1000);
    }
    return aram_address;
}
#endif

static void capture(void *buffer, u32 length, void *context)
{
    unsigned int count = PCM_META[META_CAPTURED];
    if (count >= BANK_COUNT || PCM_META[META_STATUS] != 0) {
        return;
    }
    if (buffer == NULL || length != BANK_BYTES || context != PCM_BANKS) {
        PCM_META[META_STATUS] = failure(7, (int)length);
        return;
    }
    const unsigned char *bytes = buffer;
    if (count == 0) {
        unsigned int offset = 0;
        while (offset < BANK_BYTES && bytes[offset] == 0) {
            ++offset;
        }
        if (offset == BANK_BYTES) {
            ++PCM_META[META_LEADING_ZERO];
            return;
        }
#if ANSND_TEST_PROFILE >= 21
        // The undelayed left marker anchors the start even if the right is silent.
        if (bytes[2] != 0x10 || bytes[3] != 0x00) {
            PCM_META[META_STATUS] = failure(7, 2);
            return;
        }
#endif
#if ANSND_TEST_PROFILE == 6 || ANSND_TEST_PROFILE == 13
        // Native postmix runs after the current request has sent PREPARE.
        // This command will update the live parameters on the next request.
        int rc = ansnd_stop_looping(0);
        if (rc != ANSND_ERROR_OK) {
            PCM_META[META_STATUS] = failure(10, rc);
            return;
        }
        PCM_META[META_EXIT_BANK] = count;
        ++PCM_META[META_EXIT_COMMANDS];
#endif
    }
#if ANSND_TEST_PROFILE == 24
    if (count == 0) {
        int rc = ansnd_set_voice_volume(1, 0.0f, 0.5f);
        if (rc != ANSND_ERROR_OK) {
            PCM_META[META_STATUS] = failure(15, rc);
            return;
        }
        ++PCM_META[META_LIVE_GAIN_COMMANDS];
        PCM_META[META_LIVE_GAIN_ORDINAL] = count;
    }
#elif ANSND_TEST_PROFILE == 23
    if (count == 0 || count == 2) {
        int rc = count == 0 ? ansnd_pause_voice(1) : ansnd_unpause_voice(1);
        if (rc != ANSND_ERROR_OK) {
            PCM_META[META_STATUS] = failure(14, rc);
            return;
        }
        if (count == 0) {
            ++PCM_META[META_PAUSE_COMMANDS];
            PCM_META[META_PAUSE_ORDINAL] = count;
        } else {
            ++PCM_META[META_RESUME_COMMANDS];
            PCM_META[META_RESUME_ORDINAL] = count;
        }
    }
#endif
    uint32_t pointer = (uint32_t)(uintptr_t)buffer;
    if (count < BANK_POINTER_COUNT) {
        PCM_META[META_FIRST_POINTER + count] = pointer;
    }
#if ANSND_TEST_PROFILE == 6 || ANSND_TEST_PROFILE == 13
    else {
        PCM_META[META_EXIT_POINTER_4 + count - BANK_POINTER_COUNT] = pointer;
    }
#elif ANSND_TEST_PROFILE == 24
    else {
        PCM_META[META_LIVE_GAIN_POINTER_4 + count - BANK_POINTER_COUNT] = pointer;
    }
#elif ANSND_TEST_PROFILE == 23
    else {
        PCM_META[META_PAUSE_POINTER_4 + count - BANK_POINTER_COUNT] = pointer;
    }
#elif ANSND_TEST_PROFILE == 22
    else {
        PCM_META[META_DELAY_POINTER_4] = pointer;
    }
#elif ANSND_TEST_PROFILE == 8 || ANSND_TEST_PROFILE == 15
    else {
        PCM_META[META_ADPCM_POINTER_4] = pointer;
    }
#elif ANSND_TEST_PROFILE == 10
    else {
        PCM_META[META_STARVE_POINTER_4 + count - BANK_POINTER_COUNT] = pointer;
    }
#elif ANSND_TEST_PROFILE == 11
    else {
        PCM_META[META_RESTART_POINTER_4 + count - BANK_POINTER_COUNT] = pointer;
    }
#endif
    memcpy(PCM_BANKS[count], bytes, BANK_BYTES);
    __asm__ volatile ("" ::: "memory");
    PCM_META[META_CAPTURED] = count + 1;
}

#if ANSND_TEST_PROFILE < 9 || (ANSND_TEST_PROFILE >= 16 && ANSND_TEST_PROFILE <= 20)
static int start_voices(const s32 voices[VOICE_COUNT])
{
#if ANSND_TEST_PROFILE > 0 && ANSND_TEST_PROFILE < 5
    // Native start saves and restores IRQ state. The outer lock prevents the
    // DSP request callback from publishing an incomplete set of running voices.
    u32 irq = IRQ_Disable();
#endif
    int result = ANSND_ERROR_OK;
    for (unsigned int i = 0; i < VOICE_COUNT && result == ANSND_ERROR_OK; ++i) {
        result = ansnd_start_voice((u32)voices[i]);
    }
#if ANSND_TEST_PROFILE > 0 && ANSND_TEST_PROFILE < 5
    IRQ_Restore(irq);
#endif
    return result;
}
#endif

int main(void)
{
    VIDEO_Init();
    GXRModeObj *mode = VIDEO_GetPreferredMode(NULL);
    void *framebuffer = SYS_AllocateFramebuffer(mode);
    if (framebuffer == NULL) {
        finish(failure(1, 1));
    }
    VIDEO_Configure(mode);
    VIDEO_SetNextFramebuffer(MEM_K0_TO_K1(framebuffer));
    VIDEO_SetBlack(false);
    VIDEO_Flush();
    VIDEO_WaitVSync();

#if ANSND_TEST_PROFILE >= 7 && ANSND_TEST_PROFILE <= 15
    for (unsigned int b = 0; b < ADPCM_BLOCKS + ADPCM_GUARD_BLOCKS + ADPCM_DMA_PAD_BLOCKS; ++b) {
#if ANSND_TEST_PROFILE == 15
        static const uint8_t plateaus[] = {0x66, 0xbb, 0x33};
        samples[b][0] = 0x08;
        memset(&samples[b][1], b < ADPCM_BLOCKS ? plateaus[b / 8] : 0x77,
               ADPCM_BLOCK_BYTES - 1);
#elif ANSND_TEST_PROFILE == 14
        static const int codes[] = {6, -5, 3, -2, 7, -8};
        unsigned int code = (unsigned int)codes[(b / 8) % (sizeof codes / sizeof codes[0])] & 15;
        samples[b][0] = 0x08;
        memset(&samples[b][1], (int)((code << 4) | code), ADPCM_BLOCK_BYTES - 1);
#elif ANSND_TEST_PROFILE >= 12
#if ANSND_TEST_PROFILE == 13
        if (b == 6 || b == 7) {
            samples[b][0] = 0x15;
            samples[b][1] = b == 6 ? 0x2d : 0xf2;
            continue;
        }
#endif
        if (b >= 6) {
            samples[b][0] = 0x0b;
            memset(&samples[b][1], 0x5b, ADPCM_BLOCK_BYTES - 1);
        } else {
            samples[b][0] = 0x14;
            if (b == 1) {
                samples[b][1] = 0x10;
            } else if (b == 5) {
                samples[b][7] = 0xe0;
            }
        }
#else
        if (ANSND_TEST_PROFILE >= ADPCM_END && b >= ADPCM_BLOCKS) {
            samples[b][0] = 0x0c;
            memset(&samples[b][1], 0x78, ADPCM_BLOCK_BYTES - 1);
            continue;
        }
        samples[b][0] = 4 + b % 4;
        for (unsigned int j = 0; j < ADPCM_BLOCK_SAMPLES; j += 2) {
            unsigned int high = (5 * j + 3 * b + 1) & 15;
            unsigned int low = (5 * (j + 1) + 3 * b + 1) & 15;
            samples[b][1 + j / 2] = (uint8_t)((high << 4) | low);
        }
#endif
    }
#else
    for (unsigned int i = 0; i < FRAME_COUNT; ++i) {
#if ANSND_TEST_PROFILE >= 23
        samples[0][i] = 8192;
        samples[1][i] = (int16_t)(8 * (int)i - 12000);
#elif ANSND_TEST_PROFILE >= 21
        static const int16_t right[] = {16384, -8192, 4096, -12288, 6144, -4096};
        samples[0][i] = 8192;
        samples[1][i] = right[(i / 120) % (sizeof right / sizeof right[0])];
#elif ANSND_TEST_PROFILE == 20
        static const int8_t left[] = {-100, 0, 60, -32, 0, 100};
        static const int8_t right[] = {0, 75, -45, 0, -112, -1};
        unsigned int plateau = (i / 120) % (sizeof left / sizeof left[0]);
        samples[0][2 * i] = left[plateau];
        samples[0][2 * i + 1] = right[plateau];
#elif ANSND_TEST_PROFILE == 19
        static const int8_t plateaus[] = {-100, 70, -31, 19, 100, -80};
        samples[0][i] = plateaus[(i / 120) % (sizeof plateaus / sizeof plateaus[0])];
#elif ANSND_TEST_PROFILE == 18
        static const int16_t left[] = {16000, 0, -8000, 12000, -4000, 0};
        static const int16_t right[] = {0, -12000, 6000, 0, 8000, -4000};
        unsigned int plateau = (i / 120) % (sizeof left / sizeof left[0]);
        // The public signed-16 PCM input format is big-endian L,R.
        samples[0][2 * i] = left[plateau];
        samples[0][2 * i + 1] = right[plateau];
#elif ANSND_TEST_PROFILE == 5 || ANSND_TEST_PROFILE == 6
        samples[0][i] = (int16_t)(16 * ((int)i - 300));
#elif ANSND_TEST_PROFILE > 0 && ANSND_TEST_PROFILE < 16
        static const int16_t plateaus[] = {30000, -30000, 4096, -4096, 24000, -24000};
        samples[0][i] = plateaus[(i / 120) % (sizeof plateaus / sizeof plateaus[0])];
#if ANSND_TEST_PROFILE == 4
        static const int16_t slot1[] = {28000, -28000, -2048, 2048, 15000, -15000};
        samples[1][i] = slot1[(i / 120) % (sizeof slot1 / sizeof slot1[0])];
#elif ANSND_TEST_PROFILE >= 2
        samples[1][i] = (int16_t)-samples[0][i];
#endif
#else
        samples[0][i] = (int16_t)(((int)((i / 120) % 11) - 5) * 2048);
#endif
    }
#endif
    DCFlushRange(samples, sizeof samples);
    u32 sample_address = MEM_VIRTUAL_TO_PHYSICAL(samples);
#if ANSND_TEST_PROFILE >= 9 && ANSND_TEST_PROFILE <= 11
    for (unsigned int b = 0; b < REFILL_BLOCKS + ADPCM_GUARD_BLOCKS; ++b) {
#if ANSND_TEST_PROFILE == 11
        static const int pattern[ADPCM_BLOCK_SAMPLES] = {1, 4, 2, -4, 3, 1, -3, -1, -2, 2, -1, -2, 0, 0};
        if (b >= REFILL_BLOCKS) {
            refill_samples[b][0] = 0x0b;
            memset(&refill_samples[b][1], 0x5b, ADPCM_BLOCK_BYTES - 1);
            continue;
        }
        refill_samples[b][0] = 0x14 + b % 4;
        for (unsigned int j = 0; j < ADPCM_BLOCK_SAMPLES; j += 2) {
            unsigned int high = (unsigned int)pattern[j] & 15;
            unsigned int low = (unsigned int)pattern[j + 1] & 15;
            refill_samples[b][1 + j / 2] = (uint8_t)((high << 4) | low);
        }
#else
        refill_samples[b][0] = 0x14;
#endif
    }
    DCFlushRange(refill_samples, sizeof refill_samples);
    refill_address = MEM_VIRTUAL_TO_PHYSICAL(refill_samples);
#endif

#if defined(HW_DOL)
    AR_Init(aram_allocations, sizeof aram_allocations / sizeof aram_allocations[0]);
    ARQ_Init();
    sample_address = stage_aram(sample_address, sizeof samples);
#if ANSND_TEST_PROFILE >= 9 && ANSND_TEST_PROFILE <= 11
    refill_address = stage_aram(refill_address, sizeof refill_samples);
#endif
#endif

    int rc = ansnd_register_audio_callback(capture, PCM_BANKS);
    if (rc != ANSND_ERROR_OK) {
        finish(failure(3, rc));
    }
    rc = ansnd_initialize_samplerate(ANSND_OUTPUT_SAMPLERATE_48KHZ);
    if (rc != ANSND_ERROR_OK) {
        finish(failure(4, rc));
    }

#if ANSND_TEST_PROFILE >= 7 && ANSND_TEST_PROFILE <= 15
    const ansnd_adpcm_voice_config_t config = {
        .samplerate = ANSND_TEST_SOURCE_RATE,
        .pitch = 1.0f,
        .left_volume = 0.5f,
        .right_volume = 0.25f,
        .data_ptr = sample_address,
        .sample_count = ADPCM_BLOCKS * ADPCM_BLOCK_SAMPLES,
#if ANSND_TEST_PROFILE >= 14
        .initial_predictor_scale = 0x08,
#elif ANSND_TEST_PROFILE >= 12
        .initial_predictor_scale = 0x14,
        .initial_sample_history_1 = 1536,
        .initial_sample_history_2 = (u16)-2048,
        .decode_coefficients = {[3] = 2048},
        .loop_flag = 1,
        .loop_start_offset = 14,
        .loop_end_offset = 83,
        .loop_predictor_scale = 0x14,
        .loop_sample_history_1 = (u16)-3072,
        .loop_sample_history_2 = 4096,
#else
        .initial_predictor_scale = 0x04,
#endif
#if ANSND_TEST_PROFILE == 9 || ANSND_TEST_PROFILE == 10
        .decode_coefficients = {[3] = 2048},
        .stream_callback = offer_refill,
#endif
#if ANSND_TEST_PROFILE == 8 || ANSND_TEST_PROFILE == 10 || ANSND_TEST_PROFILE == 11 || ANSND_TEST_PROFILE == 12 || ANSND_TEST_PROFILE == 13 || ANSND_TEST_PROFILE == 15
        .voice_callback = record_voice_state,
#endif
    };
#else
    ansnd_pcm_voice_config_t config = {
        .samplerate = ANSND_TEST_SOURCE_RATE,
#if ANSND_TEST_PROFILE == 19 || ANSND_TEST_PROFILE == 20
        .format = ANSND_VOICE_PCM_FORMAT_SIGNED_8_PCM,
#else
        .format = ANSND_VOICE_PCM_FORMAT_SIGNED_16_PCM,
#endif
        .channels = PCM_CHANNELS,
        .pitch = 1.0f,
        .left_volume = MULTIVOICE ? 1.0f : 0.5f,
        .right_volume = MULTIVOICE ? 1.0f : 0.25f,
        .frame_data_ptr = sample_address,
        .frame_count = LOGICAL_FRAMES,
        .start_offset = LOOPING ? 17 : 0,
        .loop_start_offset = LOOPING ? 53 : 0,
        .loop_end_offset = LOOPING ? 226 : 0,
#if ANSND_TEST_PROFILE == 6
        .voice_callback = record_voice_state,
#endif
    };
#endif
    u64 start = gettime();
#if (ANSND_TEST_PROFILE >= 9 && ANSND_TEST_PROFILE <= 15) || ANSND_TEST_PROFILE >= 21
    // Let the DSP task finish asynchronous initialization before configuring
    // the stream. The first postmix is silent because no voice is allocated.
    while (PCM_META[META_LEADING_ZERO] == 0) {
        if (timed_out(start)) {
            finish(failure(7, ANSND_ERROR_DSP_STALLED));
        }
        usleep(1000);
    }
#endif
#if ANSND_TEST_PROFILE >= 21
    // Configure and arm both allocated slots before either descriptor can
    // reach PREPARE. There are no waits while IRQs are masked.
    u32 irq = IRQ_Disable();
    unsigned int stage = 5;
    rc = ANSND_ERROR_OK;
    for (unsigned int i = 0; i < VOICE_COUNT && rc == ANSND_ERROR_OK; ++i) {
        s32 id = ansnd_allocate_voice();
        if (id != (s32)i) {
            stage = 5;
            rc = id < 0 ? id : ANSND_ERROR_INVALID_INPUT;
            break;
        }
        config.frame_data_ptr = sample_address + i * sizeof samples[0];
        config.left_volume = i == 0 ? 0.5f : 0.0f;
        config.right_volume = i == 1 ? 0.25f : 0.0f;
        config.delay = i == 1 && ANSND_TEST_PROFILE < 23 ? DELAY_US : 0;
        stage = 6;
        rc = ansnd_configure_pcm_voice((u32)id, &config);
    }
    for (unsigned int i = 0; i < VOICE_COUNT && rc == ANSND_ERROR_OK; ++i) {
        stage = 8;
        rc = ansnd_start_voice(i);
    }
    IRQ_Restore(irq);
    if (rc != ANSND_ERROR_OK) {
        finish(failure(stage, rc));
    }
#else
    s32 voices[VOICE_COUNT];
    for (unsigned int i = 0; i < VOICE_COUNT; ++i) {
        voices[i] = ansnd_allocate_voice();
        if (voices[i] < 0) {
            finish(failure(5, voices[i]));
        }
#if ANSND_TEST_PROFILE == 11
        ++PCM_META[META_RESTART_ALLOCATIONS];
#endif
        // The native configuration places voice id n in DSP parameter block n.
        if (ANSND_TEST_PROFILE >= ORDER_A && voices[i] != (s32)i) {
            finish(failure(5, voices[i]));
        }
#if ANSND_TEST_PROFILE >= 9 && ANSND_TEST_PROFILE <= 15
        // The DSP request can mark an UPDATED slot INITIALIZED even before
        // it is running. Publish configured + running as one IRQ transaction.
        u32 irq = IRQ_Disable();
        int configure_rc = ansnd_configure_adpcm_voice((u32)voices[i], &config);
        int start_rc = configure_rc == ANSND_ERROR_OK
                       ? ansnd_start_voice((u32)voices[i]) : ANSND_ERROR_OK;
        IRQ_Restore(irq);
        if (start_rc != ANSND_ERROR_OK) {
            finish(failure(8, start_rc));
        }
        rc = configure_rc;
#elif ANSND_TEST_PROFILE >= 7 && ANSND_TEST_PROFILE <= 15
        rc = ansnd_configure_adpcm_voice((u32)voices[i], &config);
#else
        bool use_second_waveform = (ANSND_TEST_PROFILE == ORDER_A && voices[i] == 2) ||
                                   ((ANSND_TEST_PROFILE == ORDER_B || ANSND_TEST_PROFILE == GAINS) &&
                                    voices[i] == 1);
        config.frame_data_ptr = sample_address + (use_second_waveform ? sizeof samples[0] : 0);
        if (ANSND_TEST_PROFILE == GAINS) {
            config.left_volume = use_second_waveform ? 0.875f : 0.75f;
            config.right_volume = use_second_waveform ? 0.5f : 0.25f;
        }
        rc = ansnd_configure_pcm_voice((u32)voices[i], &config);
#endif
        if (rc != ANSND_ERROR_OK) {
            finish(failure(6, rc));
        }
    }

#if ANSND_TEST_PROFILE < 9 || (ANSND_TEST_PROFILE >= 16 && ANSND_TEST_PROFILE <= 20)
    start = gettime();
    do {
        rc = start_voices(voices);
        if (rc != ANSND_ERROR_DSP_STALLED || timed_out(start)) {
            break;
        }
        usleep(1000);
    } while (1);
    if (rc != ANSND_ERROR_OK) {
        finish(failure(8, rc));
    }

#endif

#endif

    start = gettime();
    for (;;) {
        uint32_t status = PCM_META[META_STATUS];
        if (status != 0) {
            finish(status);
        }
#if ANSND_TEST_PROFILE == 11
        if (PCM_META[META_RESTART_FINISHED] != 0 &&
            PCM_META[META_RESTART_COMMANDS] == 0 &&
            PCM_META[META_CAPTURED] >= 5) {
            ansnd_adpcm_voice_config_t next = config;
            next.data_ptr = refill_address;
            next.sample_count = REFILL_BLOCKS * ADPCM_BLOCK_SAMPLES;
            next.decode_coefficients[3] = 2048;
            next.initial_predictor_scale = 0x14;
            next.initial_sample_history_1 = 1536;
            next.initial_sample_history_2 = (u16)-2048;
            u32 irq = IRQ_Disable();
            PCM_META[META_RESTART_COMMAND_BANK] = PCM_META[META_CAPTURED];
            int configure_rc = ansnd_configure_adpcm_voice((u32)voices[0], &next);
            int start_rc = configure_rc == ANSND_ERROR_OK
                           ? ansnd_start_voice((u32)voices[0]) : ANSND_ERROR_OK;
            if (configure_rc == ANSND_ERROR_OK && start_rc == ANSND_ERROR_OK) {
                ++PCM_META[META_RESTART_COMMANDS];
            }
            IRQ_Restore(irq);
            if (configure_rc != ANSND_ERROR_OK || start_rc != ANSND_ERROR_OK) {
                finish(failure(13, configure_rc != ANSND_ERROR_OK ? configure_rc : start_rc));
            }
        }
#endif
        if (PCM_META[META_CAPTURED] == BANK_COUNT) {
            ansnd_uninitialize();
#if ANSND_TEST_PROFILE == 6 || ANSND_TEST_PROFILE == 13
            if (PCM_META[META_EXIT_COMMANDS] != 1 || PCM_META[META_FINISHED_EVENTS] != 1) {
                finish(failure(11, (int)PCM_META[META_FINISHED_EVENTS]));
            }
#elif ANSND_TEST_PROFILE == 8 || ANSND_TEST_PROFILE == 15
            if (PCM_META[META_ADPCM_FINISHED_EVENTS] != 1) {
                finish(failure(11, (int)PCM_META[META_ADPCM_FINISHED_EVENTS]));
            }
#endif
#if ANSND_TEST_PROFILE == 9
            if (PCM_META[META_ADPCM_REFILL_OFFERED] != 1) {
                finish(failure(12, (int)PCM_META[META_ADPCM_REFILL_OFFERED]));
            }
#endif
            finish(1);
        }
        if (timed_out(start)) {
            finish(failure(9, 1));
        }
        usleep(1000);
    }
}
