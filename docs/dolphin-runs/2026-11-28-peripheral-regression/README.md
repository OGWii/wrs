# Peripheral regression probes

Dolphin 2609a ran the existing probes on private NAND copies. The
[result file](result.json) records the source revision, run ID, DOL hashes,
and log hashes.

| Probe | Passed | Scope |
| --- | ---: | --- |
| STM API | 22 | Lifecycle success and closed-interface power request rejection |
| WPAD | 110 | Empty-channel, invalid-channel, and adapter state checks |
| Bluetooth dispatch | 8 | Dispatcher test cases in the probe |
| Keyboard | 19 | Initialization and operation without a connected keyboard |

The named assertions are in the retained probe logs. Successful STM power
requests, connected controller and keyboard behavior, and physical Wii
behavior remain open.

Run the selected probes with `cargo xtask dolphin-validate --probe stm_api_probe
--probe wpad_probe --probe bt_dispatch_probe --probe keyboard_probe
--dolphin "$DOLPHIN_BIN" --timeout-seconds 150`.
