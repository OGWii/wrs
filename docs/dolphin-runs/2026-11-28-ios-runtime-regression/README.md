# IOS reload and IPC runtime regression checks

Dolphin 2609a ran the IOS reload probe on a private NAND copy. It passed
144 checks. This includes the injected launch and handshake failures and
the probe-reported version mismatch after a handoff. Actual ES launch
and fresh handshake failure cases remain open. [IOS log](ios_reload.log)

The first runtime run reached the synchronous ISFS format section and
exhausted its 90-second budget. The same DOL passed 917 checks in a fresh
profile with a 150-second budget. All 90 named formatter labels were
present. Eight of those contracts still need physical Wii evidence.

The guarded runtime build rejected a format test when the marker was
missing. Dolphin had cleared the first marker during boot. The runner
now writes the marker in the copied System Menu data directory. The rebuilt
probe passed 918 checks, including the marker check and both format paths.
All 90 named formatter labels were present again. The [compact results](result.json)
preserve the failed fixture check and run identities. [Final runtime log](runtime_probe.log)
