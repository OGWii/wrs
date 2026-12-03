# Controller lobby probe in Dolphin

Dolphin 2609a ran the `controller_join_probe` variant with a private NAND copy
and the existing GameCube input pipe. The DOL SHA-256 was
`5e3fe8a2366852b5f696b0df547fbc9bd6bf06ae558cd2fce82e3662b924ac3c`.

The runner sent L, then R while L was held, and then Start. The probe recorded
the emulated GameCube pad in player slot 1, accepted the roster, and completed
Bluetooth and USB cleanup. The summary reported **13 passes and 0 failures**.
The runner validated five captures. The saved frames show
[the joined pad](player-joined.png) and [the ready roster](roster-ready.png).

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
