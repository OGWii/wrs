# Controller lobby probe in Dolphin

Dolphin 2609a ran the `controller_join_probe` variant with a private NAND copy
and the existing GameCube input pipe. The updated DOL SHA-256 was
`ea077d10e0b7a4e25f81b129d6918c8f64062c910241c7bf1def74571bbb97ec`.
The normal Wii DOL built with SHA-256
`b2cac91f9657794ab98f596e888046cddace68492f686fe19b575a7c45808767`.

The runner sent L, then R while L was held, and then Start. The probe recorded
the emulated GameCube pad in player slot 1, accepted the roster, and completed
Bluetooth and USB cleanup. The summary reported **13 passes and 0 failures**.
The runner validated five captures. The saved frames show
[the joined pad](player-joined.png) and [the ready roster](roster-ready.png).

The updated layout uses the existing console safe area and framebuffer
blitter. An earlier capture retained only the last byte of each color pair
when the blitter wrote four separate bytes. The final run writes each aligned
pair as one word and shows the expected colors.

```text
INFO Lobby player 1 GameCube
PASS A joined controller confirms a nonempty roster
PASS Bluetooth shutdown completed
PASS Controller lobby completes
PASS summary passes=13 fails=0
```

Host tests exercised four slots, a fifth controller, a disconnected or replaced
source, a new button press, and Wii Remote button mapping at the roster boundary.
The Dolphin run used one emulated GameCube pad. Wireless controller discovery,
physical pairing, and the Homebrew Channel return path remain unverified.
