/*
 * Synthetic ABI probe. Includes the original, separately fetched headers;
 * neither upstream header nor upstream executable code is vendored here.
 */
#include <stddef.h>

#if defined(USB_LOADER_GX)
#include "NIN_Config.h"
#define MEM_FIELD MemCardBlocksV4
#define FIXTURE_MAGIC NIN_MAGIC
#define FIXTURE_CONFIG (NIN_CFG_BBA_EMU | NIN_CFG_USB | NIN_CFG_AUTO_BOOT | NIN_CFG_MEMCARDEMU)
#define FIXTURE_VIDEO NIN_VID_NONE
#define FIXTURE_ID 0x47584558u /* "GXEX" */
#define FIXTURE_PADS 3
#define FIXTURE_MEM 1
#define FIXTURE_SCALE 80
#define FIXTURE_OFFSET (-12)
#define FIXTURE_SLOT 2
#else
#include "CommonConfig.h"
#define MEM_FIELD MemCardBlocks
#define FIXTURE_MAGIC 0x01070cf6u
/* Include unknown bits to verify the Rust reader doesn't drop them. */
#define FIXTURE_CONFIG ((1u << 30) | NIN_CFG_HYBRID_EXI | NIN_CFG_USB | NIN_CFG_AUTO_BOOT | NIN_CFG_MEMCARDEMU)
#define FIXTURE_VIDEO ((1u << 31) | NIN_VID_FORCE | NIN_VID_PATCH_PAL50)
#define FIXTURE_ID 0x54455354u /* "TEST" */
#define FIXTURE_PADS 4
#define FIXTURE_MEM 2
#define FIXTURE_SCALE (-2)
#define FIXTURE_OFFSET 7
#define FIXTURE_SLOT 4
#endif

_Static_assert(__BYTE_ORDER__ == __ORDER_BIG_ENDIAN__, "big-endian target required");
_Static_assert(sizeof(NIN_CFG) == 548 && _Alignof(NIN_CFG) == 4, "record ABI");
_Static_assert(offsetof(NIN_CFG, Magicbytes) == 0, "magic offset");
_Static_assert(offsetof(NIN_CFG, Version) == 4, "version offset");
_Static_assert(offsetof(NIN_CFG, Config) == 8, "flags offset");
_Static_assert(offsetof(NIN_CFG, VideoMode) == 12, "video mode offset");
_Static_assert(offsetof(NIN_CFG, Language) == 16, "language offset");
_Static_assert(offsetof(NIN_CFG, GamePath) == 20, "game path offset");
_Static_assert(offsetof(NIN_CFG, CheatPath) == 275, "cheat path offset");
_Static_assert(offsetof(NIN_CFG, MaxPads) == 532, "player count offset");
_Static_assert(offsetof(NIN_CFG, GameID) == 536, "game id offset");
_Static_assert(offsetof(NIN_CFG, MEM_FIELD) == 540, "memory card option offset");
_Static_assert(offsetof(NIN_CFG, VideoScale) == 541, "video scale offset");
_Static_assert(offsetof(NIN_CFG, VideoOffset) == 542, "video offset offset");
_Static_assert(offsetof(NIN_CFG, NetworkProfile) == 543, "network profile offset");
_Static_assert(offsetof(NIN_CFG, WiiUGamepadSlot) == 544, "GamePad slot offset");

__attribute__((used, section(".nincfg")))
const NIN_CFG fixture = {
    .Magicbytes = FIXTURE_MAGIC,
    .Version = NIN_CFG_VERSION,
    .Config = FIXTURE_CONFIG,
    .VideoMode = FIXTURE_VIDEO,
    .Language = (unsigned int)NIN_LAN_AUTO,
    .GamePath = "/games/Fixture/game.iso",
#ifndef USB_LOADER_GX
    .CheatPath = "/codes/TEST01.gct",
    .NetworkProfile = 3,
#endif
    .MaxPads = FIXTURE_PADS,
    .GameID = FIXTURE_ID,
    .MEM_FIELD = FIXTURE_MEM,
    .VideoScale = FIXTURE_SCALE,
    .VideoOffset = FIXTURE_OFFSET,
    .WiiUGamepadSlot = FIXTURE_SLOT,
};
