# Application HOME overlay

This SDK component contains the portable HOME menu policy, software
drawing, and app-owned host bridge moved from HBC. It allocates no
input buffer and contains no GX or system-hook implementation. See
[Source notices](NOTICE.md) before redistributing.

## Host contract

- Map the application’s input press edges to OverlayInput. Pass whether
  HOME is still held and use the menu viewport for any pointer coordinates.
  An unmapped press may dismiss the DEV pause, but does not select a command.
- Run HomeOverlaySession on the app/render thread. The application
  implements OverlayHost and, for a synchronous loop, OverlayLoopHost.
  The host keeps ownership of the game loop, GX, framebuffer, and input.
- Use a writable copy of the finished RGBA8888 frame, not a live GX buffer.
  Supply a text renderer and use the app's present path. Return errors to
  the session. Restore the app's original video and input state on
  both normal close and failure.
- The overlay returns requests. The host checks and executes them, or
  reports failure. Pause/resume, controller discovery and input ownership
  remain the app's responsibility. HBC-specific pages are only enabled
  by its adapter.

## Shared Controllers screen

- Keep one `controller_dashboard::ControllerDashboard` per app. Update it
  from the app's existing `ControllerSnapshot`. Use its roster for player
  assignment and its discovery state for the pairing status.
- Draw through `controller_render` and the app's `menu_canvas::MenuCanvas`
  implementation. The same drawing code provides the roster, controller
  test, Wii Remote details, and wireless settings screens. Use the supplied
  hit-test functions with the same 640×480 or 852×480 logical coordinates.
- The app chooses when to open or close the menu and keeps HOME input out of
  gameplay while the menu has focus. Map press edges to `Key`. Use the
  menu model to interpret focus and actions, then execute discovery, LEDs,
  rumble, or other device operations through the app's existing SDK services.
- The standalone `draw_controller_dashboard` screen and the in-HOME
  `draw_controller_roster_panel` both use the same controller state. Apps do
  not need to copy HBC's renderer, font, artwork, GX code, or render loop.

### Single Joy-Con menu controls

Hold either Joy-Con sideways with the rail up and the stick on the left.
Use the stick to move. The right face button confirms and the bottom face
button goes back. On Joy-Con (L) these are the printed Down and Left arrow
buttons; Capture opens HOME. The left face arrows do not trigger the
dashboard's Up/Down discovery shortcuts. Other controllers can still use
those shortcuts on the same frame. On Joy-Con (R) these are X and A; the HOME
button opens HOME. ZL repeats the L action (previous page in HBC); ZR
repeats the R action (next page). SL+SR is reserved for controller setup,
not menu actions.
`joycon_menu::JoyConMenuProfile` provides the same maps to SDK apps. Raw
controller buttons, joined Joy-Cons, and gameplay mappings are unchanged.

The standalone dashboard closes on either sideways Back or HOME (Capture
on the left half). The roster keeps the assignment on exit. SL and SR do
not mean Ready or Back in this dashboard.

### Change Order

Use `HomeRosterFocus::ChangeOrder` to open the SDK order editor. Feed each
current controller snapshot to the dashboard while the editor is open.
A new controller chord claims the next available position in the preview:
Wii Remote 1+2, single Joy-Con SL+SR, or pad L+R. Wired GameCube ports stay
fixed. The preview is separate from the committed roster and does not
drive player lights or controller actions.

Use `PlayerOrderAction` for Confirm, Back, and HOME. Apply keeps each
selected controller in the slot shown in the latest preview. For example,
if P1 disconnects while a wired pad occupies P2, the player shown in P3
stays in P3. Unselected connected controllers fill open slots in their
previous order. Back and HOME discard the preview. The app uses
the committed roster for player lights and gameplay routing. The order
editor does not change WPAD channels, the controller manager's default
player assignment, or saved Bluetooth pairings.

This import does not add a console-wide HOME hook. A second app must opt in.
A physical Wii test of graphics-state and input restoration in that app is
pending; a host test or PowerPC build does not prove it.

### Direct Change Player Order shortcut

Keep a `PlayerOrderMenu::default()` in a game that only needs Change Order.
This opens the shared editor directly, not a system menu or a pairing screen.

1. Scan once. Call `let pause = menu.update(&snapshot);` before game input.
   Pass `menu.slots()` to `manager.sync_switch_player_lights`. Slots show
   committed order. Apps that preserve their own player assignments can copy
   `menu.applied_order().copied()` immediately after update. Only Apply with a
   live Bluetooth selection produces this one-frame event, never Back, empty
   Apply or hotplug. Match full controller IDs, including generation, and keep
   gameplay mapping in the app.
2. While `pause` is true, skip game input and simulation. While
   `menu.is_open()`, draw a fresh background and call `menu.draw(&mut canvas)`.
   Continue scanning and presenting on the app's normal frame schedule.
   Release buttons and center sticks (within 8192) before gameplay resumes.
3. For software display, `XfbMenuCanvas::new(words, width, height, stride_words)`
   borrows a writable back buffer of packed Y0 Cb Y1 Cr words. Pass physical
   dimensions and the actual row pitch in u32 words. Invalid layouts return
   `None`. The app owns synchronization, cache maintenance and presentation.

Use HOME, left Joy-Con Capture, GameCube Start+Z, or Start+Select on generic
HID and Xbox pads. Release before selecting. Use Confirm to apply, Back or
HOME to cancel. The normal Joy-Con grip profiles and order chords apply.
Only devices with the corresponding mapped buttons can issue each command.
The order editor reorders Bluetooth players, keeping GameCube positions
and assigned USB pads fixed. A manager-assigned USB position takes priority
over a newly detected GameCube pad at that same occupied position. It does not discover or reconnect devices.
