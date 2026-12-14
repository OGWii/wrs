# Rust as a systems language for Wii

The goal is to let a developer choose Rust for a native Wii program from the
start. A Rust port is useful validation, but matching C line for line is not
the goal. Use C as a compatibility reference. Put reusable implementations in
the SDK and keep application policy in the application.

| Area | What demonstrates readiness |
| --- | --- |
| Toolchain and runtime | A clean checkout builds a small native application with documented tools. The application starts, allocates memory, reports errors, and exits on a Wii. |
| Devices and services | An application can use documented input, storage, video, audio, and networking APIs. It can start and stop a service without losing outstanding work or leaving resources owned after the program exits. |
| Application lifecycle | A real channel launches representative applications from SD and USB. Tests distinguish normal launch, IOS reload, application return, and interrupted cleanup. |
| Diagnostics | A developer can reproduce a failure from the command, source revision, and captured result. The docs identify the failing operation and how to return to a usable state. |
| Compatibility | Compare relevant behavior to the C reference. Record intentional differences and keep native Rust interfaces available without a C runtime dependency. |

Prioritize device ownership and launch recovery: HBC can validate those SDK
contracts on a path real users take. Test reference applications separately;
a result in one is not automatic evidence for another.

The [Wii std developer preview](wii-std-developer-preview.md) now covers an
independent starter, locked build, HBC package, and repeated application
launch and return in Dolphin. Physical Wii acceptance remains open.

Track current status in [Implementation status](implementation-status.md).
Host tests establish portable logic. A Wii target build checks compilation and
linking when a binary is built. Dolphin tests establish only the behavior in
the named emulator run. Claims about IOS and physical devices require
[real Wii evidence](wii-hardware-validation.md).
