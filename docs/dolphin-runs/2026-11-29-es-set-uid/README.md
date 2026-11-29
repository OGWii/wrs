# ES set_uid effect in Dolphin

On 2026-11-29, `general_probe` ran in Dolphin 2609a with a private NAND
copy and `LIBOGC_DOLPHIN_ES_OPERATION=set_uid`. The runner checked the
installed Homebrew Channel TMD SHA-256
`f84e20c6e30d6dfe77002a66260d4fce42888d3e567cbb81b1990cee6e2effb4`
and checked each content file against the size and SHA-1 in that TMD.
The DOL SHA-256 was
`1e927f905d283dbcf6e1451fbf0086d7d4e774c75e06a1d85526630e0309c321`.

The probe opened ES and read the stored TMD. ISFS already allowed the TMD
read before the call. `set_uid` returned `-1017`; no successful identity
change or access transition was observed. The other general probe checks
reported 94 passes and no failures. The runner recorded the effect as
**unverified**. A successful request and a fixture with a measurable access
transition remain necessary. Title and content operations require separate
effect checks.

The source report is at
`target/dolphin-validation/1795965539-69ca0f141533-1811/general_probe/result.json`.
That generated directory is temporary. The relevant probe output follows:

```text
INFO ES set_uid init=0
INFO ISFS HBC TMD access before set_uid: allowed
INFO ES stored HBC TMD result=0
INFO ES set_uid HBC result=-1017
INFO ES_SET_UID_EFFECT_UNVERIFIED: IOS rejected the installed HBC title
PASS summary passes=94 fails=0
```

The diagnostic rerun used the same fixture and Dolphin version. Its DOL
SHA-256 was
`983b52935772a95e6536f9ba0deb02771941761ad27606edeab1796815bf7c23`.
The runner enabled IOS_ES logging and recorded `unverified`:

```text
INFO ISFS HBC TMD open before set_uid=0
INFO ES set_uid HBC result=-1017
E[IOS_ES]: SetUID: Permission check failed with error -1017
PASS summary passes=95 fails=0
```

[Dolphin 2609a ES checks the caller before looking up the target title](https://github.com/dolphin-emu/dolphin/blob/2609a/Source/Core/Core/IOS/ES/ES.cpp#L253-L307).
A different target title by itself cannot resolve this rejection. The positive
case needs an authorized caller and a title-owned file that returns ISFS
access denied (`-102`) before the call. The probe now requires that exact
error and initializes ISFS after a successful call before it checks the read.
