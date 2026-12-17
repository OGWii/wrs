# Documentation guide

Use this guide to find the current state of the project and the evidence behind it.

Start with the [Wii std developer preview](wii-std-developer-preview.md) to
build and package a first application. See the
[example source and setup](../examples/hello-wii/README.md) and
[recorded Dolphin results](../DEVELOPMENT_RESULTS.md#2026-12-14-wii-std-developer-preview).
The installed-channel acceptance run needs a separately supplied fixture.

- [Implementation status](implementation-status.md) describes completed work,
  open work, and acceptance limits. The [generated inventory](generated/implementation-status.md)
  gives the detailed crate and API inventory.
- [Evidence and open work](evidence-summary.md) summarizes the ledgers and
  explains what each type of evidence can establish.
- [Verification guide](verification.md) lists host, target, probe, and milestone
  commands and explains their limits.
- [Dolphin batch guide](api-probe-batch.md) explains how to select APIs, run
  probes, and update the evidence registry. [Development results](../DEVELOPMENT_RESULTS.md)
  links to saved runs.
- [Wii systems roadmap](wii-systems-roadmap.md) defines the project goal and
  its release evidence. [USB HID lifecycle](usb-hid-lifecycle.md) describes
  report ownership and the application handoff contract.
- [Architecture](architecture.md) and [crate roles](crate-roles.md) explain the
  workspace boundaries. [API documentation](api.md) describes the API surface.
- [Portable controller protocols](portable-controller-protocol.md) describes the shared Broadway and Starlet build boundary.
- [Loader port foundations](loader-port-foundations.md) covers Nintendont handoff
  bytes, read-only game images, and the reusable Starlet replay probe.
- [Original Joy-Con pairing](joycon-classic-pairing.md) covers SDK ownership, grip selection, and the opt-in reconnect probe.
- [Shared Mii SDK](mii-sdk.md) covers records, rendering, and evidence limits.
- [Read-only exFAT](exfat.md) describes the API for sector-zero volumes and
  primary MBR partitions.
- [License and source notices](source-licenses.md) identify the known upstream
  licenses and remaining provenance review.
- [Selected upstream notices](third-party-notices.md) retain attribution from
  the C reference files.
- [External dependencies](dependencies.md) records tools and source checkouts
  that are not included in this repository.
- [Wii hardware validation](wii-hardware-validation.md) explains the physical
  test procedure and evidence requirements. [Probe instructions](../probes/README.md)
  describe target probes, including the physical AESND and USB procedures.
  Dolphin results do not replace physical hardware results.
- [Wii standard library checklist](wii-std-checklist.md) tracks its implementation
  and acceptance work. [Contract gaps](wii-std-contract-gaps.md) records limits.
- [Review records](review/) contain detailed component findings and evidence.
  Use the implementation status to find current priorities before reading the
  individual records. [Hardware evidence](hardware-evidence/) contains saved
  run evidence; check its dates and scope before using it for a claim.

The top-level [README](../README.md) contains a project overview and quick start.
For agent work, read [AGENTS.md](../AGENTS.md) and the parent instructions first.
