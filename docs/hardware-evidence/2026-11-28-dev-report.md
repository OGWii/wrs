# Physical Wii development report, 2026-11-28

Wiiload uploaded the locked cache and DMA probe from the Mac at
`192.168.2.1` to the Wii at `192.168.2.4`. The report listener at TCP
port 4298 received no connection. The focused development wrapper probe
uses the same reporter and does not run cache or DMA checks.

| Run | Probe variant | Result |
| --- | --- | --- |
| [1795903980-314631000](1795903980-314631000.json) | Cache and DMA probe | No report connection. Upload port returned after 23.4 seconds. |
| [1795904698-862617000](1795904698-862617000.json) | Development wrapper with screen output | No report connection. Upload port returned after 16.8 seconds. |
| [1795904783-435068000](1795904783-435068000.json) | Development wrapper with active network attachment before full initialization | No report connection. Upload port returned after 35.2 seconds. |
| [1795904874-528974000](1795904874-528974000.json) | Original development wrapper with a 25-second deliberate stall | No report connection. Upload port returned after 39.1 seconds. The operator saw the probe screen followed by HBC. |

The operator's photos show the development wrapper screen with
`Entry stage=6 result=0`, `Recovery=1`, and
`report=-2147483648`. The last value is the initial value before the
report worker publishes a result. The second photo shows the Homebrew
Channel after return. The photos do not show which network operation
the worker reached. The active network attachment experiment did not
restore report delivery, so its source change was removed.
