# VI blanking and retrace

C libogc reference: `635e9e02878dbdc11a5077089e973df33a93fea5`,
`VIDEO_SetBlack` → `__setVerticalRegs` → `VIDEO_Flush` → `__VISetRegs`.
The SDK base was `631e3eaaaf3dd7008d9eab77c62b009b54504cc2`.

- Host: the video harness passed 9/9, including 3 new tests of the production blanking state.
- Target: SDK runtime probe code compiled. The stock SDK probe runner's full runtime suite was not executed: the cloud has no installed System Menu NAND for that suite.
- Dolphin 2609b, OpenGL with software rendering and a private profile:
  [the focused HBC probe](dolphin-vi-latch.txt) called the SDK directly on PowerPC.
  DOL SHA-256 `e7de6cc015e07845e83797295e21ae67250e2ed3f3c8e82c3d2ac5cda36748e9`.
  Timing stayed `0f06` through the staged write and flush, latched `0006` on retrace,
  and restored `0f06` only after the second flush and retrace. The HBC browser opened.
- SDK source and hardware-register audits passed. `check-inventory` fails on
  stale `ogc-network-sys::net_bind` evidence, including on the clean SDK base.
- Physical Wii: not run; the hardware black-screen cause and independent re-review remain open.
