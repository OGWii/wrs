# Bluetooth setup failure completion in Dolphin

The existing runner used `cargo xtask dolphin-validate --probe bt_dispatch_probe`
with Dolphin 2609a, a private profile, and a copy of the installed NAND. The
DOL SHA-256 was
`7f16b11403e16736073657ac083d81d06d4cdab85432f608b2714fd0c58444f2`.

The probe passed 8 checks with zero failures. The dispatcher check exercises
the production failure handler with two allocated PCBs and an injected
`ERR_IF`. Each callback receives the expected error once, and each PCB returns
to ready. The same check covers distinct setup slots and routing by peer
address. The runner validated two page captures. See the [probe log](probe.log).

The probe does not establish live Bluetooth connection setup or addressless
HCI Command Status routing. Those cases and physical Wii behavior remain open.
