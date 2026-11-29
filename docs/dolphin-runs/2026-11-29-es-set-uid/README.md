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
