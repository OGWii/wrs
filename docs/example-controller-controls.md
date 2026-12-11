# Example DOL controller controls

The four games below poll the shared controller manager. Default Wii builds
enable GameCube pads, Wii Remotes, supported USB and Bluetooth HID devices,
and the Joy-Con join chord. Device-specific support depends on the SDK
mapping, not just the availability of a transport.

| Example | Manual controls |
| --- | --- |
| `autoplay_2048` | D-pad or left stick moves tiles and changes menu selection; A confirms, B goes back, and Start opens the title menu or pauses play. Left and right change audio levels in Options. Best score and audio levels save to GameCube memory-card slot A or B when a card is available. |
| `sudoku` | The D-pad or primary stick moves the cell cursor, A advances a value, and B clears a value. |
| `snake-gc` | The D-pad or primary stick changes direction; A or Start enters human mode. |
| `letter-flip` | One controller owns each round. See [Letter Flip controls](../examples/letter-flip/README.md#controls) for remote orientation and single Joy-Con controls. |

In Sudoku and 2048, press HOME (Capture on the left Joy-Con), GameCube
Start+Z, or mapped Xbox/generic HID Start+Select on one controller to open
**Change Player Order**. This is the shared SDK editor, not a system-wide
HOME menu. Release the shortcut, then use the joining gestures shown on
screen. Confirm to apply or Back to cancel. Gameplay pauses while the
editor owns input and resumes after buttons and sticks return to neutral.
The games retain their own single-player action mappings.

For Sudoku, 2048 and Snake, disabling default features omits Bluetooth.
2048 then uses GameCube pads only; Sudoku and Snake keep USB enabled.
Letter Flip is a Wii application and always enables USB and Bluetooth.

## Source and evidence boundary

The screen-specific Rust control actions and available C references are listed
in [`controller-action-matrices.md`](controller-action-matrices.md). The seven
Rust examples do not have matching C game sources in this checkout. Their
control descriptions are Rust source behavior, not C-to-Rust parity findings
or runtime results. The exact-device evidence baseline is in
[`config/controller-devices.csv`](../config/controller-devices.csv). A control
mapping, HID parser, or Bluetooth decoder in source does not prove that a named
physical controller is detected, mapped correctly, reconnects, or works on Wii.
