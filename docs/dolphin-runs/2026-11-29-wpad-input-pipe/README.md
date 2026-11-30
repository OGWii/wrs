# WPAD Dolphin input pipe

The run used the existing `wpad_probe` with Dolphin's named Wii Remote input
pipe. The runner created `WiimoteNew.ini` and mapped buttons and the D-pad to
the pipe. The recorded run passed 110 checks.

The input setup caused Bluetooth activity: the probe recorded 169 ACL packets,
63 reports, and one connection attempt. It did not establish a usable
controller session. The HID slot ended disconnected with a zero-length report,
the WPAD channel query returned `-1`, and guest inquiry reported HCI status
255. This run does not verify a controller connection or input report through
WPAD or HID.

See [suite.json](suite.json) and [the probe log](wpad_probe/probe.log) for the
full report.
