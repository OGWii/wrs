# Wii standard runtime startup in Dolphin

On 2026-11-29, `cargo xtask dolphin-validate --probe wii_std_thread_probe`
ran with Dolphin 2609a and a private NAND copy. The DOL SHA-256 was
`82216c9c611dba252bea775d54ff45cca0f761549d1536f4d8322b8bd1872f77`.
The runner reported 64 passing checks and zero failures.

The normal startup hook invokes `__wii_std_initialize` once, before main. The
hook calls `ogc_std_runtime::initialize` and stores its result. The probe
checked the stored successful result and the initialized heap. It also checked
the running runtime phase, the initial LWP thread, and loader arguments. The
probe did not invoke initialization again. The relevant output was:

```text
PASS early system and heap startup completed
PASS compiler-generated entry selected Wii PAL
PASS Rust main is the initial LWP thread
PASS summary passes=64 fails=0
```

This evidence covers the successful startup path in Dolphin for
`__wii_std_initialize` and `initialize`. The inventory checks the production
call chain and the probe's startup result and heap checks. Startup failures
and physical Wii behavior remain open. See the [saved probe output](startup-probe.log).
The generated run report was
`target/dolphin-validation/1795976628-e15c32665bea-12765/suite.json`.

A second run added network snapshot checks to the same probe. The DOL SHA-256
was `5a5da7812e0e4b67dbfdeed767ff13a12a7cd4e3d9d0febbfeca309119533e08`.
The probe opened a UDP socket, observed one additional live socket in
`network_snapshot`, closed the socket, and observed the original count with no
additional close failure. Both named checks passed. The complete run reported
66 passes and zero failures. Other snapshot fields and physical Wii behavior
remain open. The generated report is
`target/dolphin-validation/1795976709-e15c32665bea-13587/suite.json`.
