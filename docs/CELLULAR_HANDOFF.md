# Cellular handoff — MIX 4 (odin) Skyward recovery

> Status snapshot: 2026-12-14 · session `ses_ffe5d9411ef1cffeYYeDaRSp1R`
> Goal: `recovery cellular --apn ctnet` in recovery → IP → `rmnet_data*` → real connectivity
> Device: Xiaomi MIX 4 (odin / SM8350), adb `7395f737`, currently in recovery,
> China Telecom SIM, slot `_b`.

This file is the continuation record for the next machine. Everything below was
verified on the phone; commands are reproducible as written.

---

## 1. Where we stand

| Sub-goal | State | Evidence |
|---|---|---|
| Modem bring-up (QRTR/QMI full chain) | **done** | modem `ONLINE`; DMS/NAS/WDS/UIM/PDC all answer; SIM present, USIM `state=7` (ready) |
| Carrier config (MBN) load + select + activate | **done** | PDC `GetSelected` returns `hVoLTE_OPNMKT_CT`, id `b4ab0f078ea2cbf2acc800fe21944ce04c225db6`, selection survives modem SSR |
| UIM subscription binding | **done** | `UIM 0x38` sets `primary = 0x0001`, USIM app `state=7`; persisted in EFS across 19 modem crashes |
| WDS/NAS subscription binding | **done** | `WDS 0xAF` then `WDS 0xB0` on the **same socket** now reports subscription `1` (was `0xff`) |
| Band / mode preference | **done** | `NAS 0x34`: mode pref `0x007f`, LTE/TDSCDMA/NR band maps all non-zero |
| **Network registration** | **blocked** | `NAS 0x25` (home network) → `NOT_PROVISIONED (0x10)`; `NAS 0x24` `srv_status = 0`; home PLMN reads `000 00` |
| Dial / IP / rmnet / connectivity | not reached | depends on registration |

**One-line summary:** every QMI-side prerequisite is now satisfied; the modem
still refuses to hand NAS a subscription, so it never attaches.

---

## 2. What was proven this session

### 2.1 `UIM 0x38` — the earlier blocker, solved

Earlier attempts (~60 variants) all returned `MALFORMED (0x01)`. The cause was
**the wrong AID**, not the framing. Reference implementation:
`AERA-src/dodge/mobile_data/sim.hpp`.

```cpp
Tlv(request, 1, {subscription == 2 ? 2 : 0, 1});   // TLV 0x01 = {session_type, activate}
Bytes app{card.slot, card.aid.size()};
app.insert(app.end(), card.aid.begin(), card.aid.end());
Tlv(request, 0x10, app);                            // TLV 0x10 = {slot, aid_len, aid}
```

The card exposes two applications (parsed out of `UIM 0x2F` TLV `0x10`):

| # | type | AID | identity |
|---|---|---|---|
| 0 | 4 | `a0000003431002ff86ff0389ffffffff` | CSIM (3GPP2) |
| 1 | **2** | `a0000000871002ff86ff0389ffffffff` | **USIM (3GPP)** — this is the one `ProvisioningCandidate` wants (`type == 2`) |

Working request (26 bytes), verified `SUCCESS` and it sticks:

```
qmi_q7 0 <uim_port> 0x38 01020000011012000110a0000000871002ff86ff0389ffffffff
```

Result: `primary = 0x0001`, USIM `state = 7` (was `0xffff` / `state = 1`).

`session_type` scan (0…12) with the correct AID: only **0** is correct for the
primary subscription. `2` and `10` return success but **wipe `primary` back to
`0xffff`** — do not use them.

### 2.2 PDC — carrier config is selected *and* activated

PDC's service id is **`0x24` (36), not `0x41`** as older notes claimed. It was
recovered from `qcril/libqmiservices.so` (`pdc_qmi_idl_service_object_v01`,
field `[2]`). It shows up in `qrtr_dump` mislabelled as "CAT"; on this boot it
sits at `node=0 port=25`.

| msg | purpose | payload that works |
|---|---|---|
| `0x20` | register for indications | `10 01 00 01` |
| `0x22` | GetSelected | `01 04 00 <type u32>` + `10 04 00 01 00 00 00` |
| `0x24` | ListConfigs | `10 04 00 01 00 00 00` + `11 04 00 <type u32>` |
| `0x26` | LoadConfig (chunked, real MBN bytes only) | see `pdc_load.c` |
| `0x23` | SetSelected | `01 15 00 14 <20-byte id>` |
| `0x27` | **Activate** | `01 04 00 00 00 00 00` (cfgtype u32 = 0) → `SUCCESS` + indication `00 00` |

PDC replies arrive as **indications (type `0x04`)**, so single-shot `qmi_q7`
misses them — use `qmi_ind`, which drains every packet.

The CT MBN lives at
`/vendor/firmware_mnt/image/modem_pr/mcfg/configs/mcfg_sw/generic/China/CT/Commercial/hVoLTE_OpenMkt/mcfg_sw.mbn`
(95440 bytes) and can be pushed with `pdc_load <port> <mbn_path> <id>`.

### 2.3 Subscription bind is **per client connection**

QMI `NAS 0x45` / `WDS 0xAF` bind to the calling client. Running the bind in one
process and the query in another silently leaves the query unbound — that is why
`WDS 0xB0` kept returning `0xff`. Fix: one socket for both.

`qmi_seq.c` (this session) does exactly that:

```
qmi_seq 0 <wds_port> 0xaf:01040001000000 0xb0
#   → 0xB0 TLV 0x10 = 01 00 00 00   (subscription 1)
```

Encodings: `WDS 0xAF` takes a **u32** (`01 04 00 01 00 00 00`, 7 bytes — note
there is no padding byte; an 8-byte variant is `MALFORMED`),
`NAS 0x45` takes a **u8** (`01 01 00 00` = subscription 1 → value 0).

### 2.4 DMS operating mode

`DMS 0x2D` reads back **5** after every modem boot; `DMS 0x2E` with `01 01 00 00`
sets it to `0` (ONLINE). While ONLINE the modem actually sees an RF cell —
`NAS 0x24` TLV `0x01` last byte becomes `0c` (NR5G) instead of `00`.

But ONLINE and an active UIM provisioning session **cannot coexist on this
firmware**: see §4.

---

## 3. Reproducible bring-up

Ports are re-allocated on every modem restart — **never hardcode them**:

```
qrtr_lookup 0x03   # NAS
qrtr_lookup 0x02   # DMS
qrtr_lookup 0x01   # WDS
qrtr_lookup 0x0b   # UIM
qrtr_lookup 0x24   # PDC
```

Boot order that keeps the modem alive (`archive/scripts/all_in_one.sh`):

```
RELATED > /sys/devices/platform/soc/4080000.qcom,mss/subsys8/restart_level
echo -n /vendor/firmware_mnt/image > /sys/module/firmware_class/parameters/path
mount --bind /skyward/persist /mnt/vendor/persist      # fixes the RFS broken symlink
/vendor/bin/tftp_server &                              # before modem boot (0x1000)
/vendor/bin/rmt_storage &                              # before insmod (else 65s DOG fatal)
insmod /data/local/tmp/modem_loader.ko
/data/local/tmp/qmi_keepalive &
```

Then: `UIM 0x38` → `WDS 0xAF` → `NAS 0x45` (all in mode 5, see §4) → poll `NAS 0x24`.

Building the tools:

```
clang --target=aarch64-linux-android30 -static -O2 -o <out> <src>.c
```

Building the recovery image:

```powershell
$env:PATH = "C:\Users\hanji\.cargo\bin;" + $env:PATH
$env:NDK_HOME = 'F:\DevCache\android\sdk\ndk\android-ndk-r29'
$env:SKYWARD_ODIN_STOCK  = 'F:\手机刷机\小米MIX4\payload-dumper-go-64\img\boot.img'
$env:SKYWARD_ODIN_OUT    = '<repo>\out\skyward-odin.img'
python devices\odin\pack\build.py
```

(The `cellular` subcommand only exists on the **B** slot build.)

---

## 4. The remaining blocker

`NAS 0x25` (home network) answers `NOT_PROVISIONED (0x10)` and `NAS 0x44` shows
the home PLMN as `000 00`, i.e. **the modem never hands NAS the SIM's IMSI**
(should be `460115471648616` → 460 11). `NAS 0x24` therefore keeps
`srv_status = 0` and no attach is attempted.

Everything that could feed NAS has already been tried and works: `UIM 0x38`
(succeeds, persists), `NAS 0x45` (succeeds, same-socket), PDC activate, band and
mode preference. UIM itself reads the card fine — `UIM 0x47` recovers the ICCID
`898603…`, so SIM communication is healthy.

### 4.1 The firmware crash (important, do not re-derive)

Modem dies with an identical exception every time:

```
EX:kernel:0x0:enl2_dl:0x15c PC=0xc0821af0 LR=0xd8abe0fc BADVA=0x0 CAUSE=0x7103
```

`restart_level = RELATED` keeps it a modem-only restart. Watch it with:

```
dmesg | grep -c 'Restart sequence for modem completed'   # crash counter
```

It reached 19 during this session. The trigger is deterministic:

| sequence | outcome |
|---|---|
| `DMS 0x2E` ONLINE while `primary = 0xffff` | safe, mode stays 0 |
| `DMS 0x2E` ONLINE while `primary = 0x0001` | **crash**, and `primary` is reset to `0xffff` |
| `UIM 0x38` while mode = 0 (ONLINE) | **crash** (reproduced 8/8 and again after a 60 s settle) |

So the two states we need — ONLINE and a provisioned UIM session — are mutually
exclusive on this firmware. A 60 s gap on either side does not help. This is the
single thing to break next.

`echo reset > .../subsys8/system_debug` writes successfully but is a **no-op**
(no SSR in dmesg); `state` is mode `0444` and cannot be written.

### 4.2 Candidate next steps, in order

1. **Decouple the crash from the attach attempt.** `enl2_dl` is an L2 downlink
   path, which suggests the modem dies while setting up a bearer/RRC — likely a
   bad or mismatched MBN. Test by clearing/deactivating the PDC selection
   (`0x23 SetSelected` with `01 01 00 00`, i.e. `id_len = 0`) and re-running the
   ONLINE sequence. If the crash stops, the CT MBN is the culprit and a
   different one (or the stock default) should be selected.
2. **`mcfg_autoselect_by_uim`** — the EFS item that makes the modem pick its MBN
   from the IMSI. Without it the modem may never run the UIM-matched
   provisioning path that arms NAS. EFS images are IMGEFS1, magic `49 4d 47 45
   46 53 31` at offset `0x28`; dumps live in `/data/local/tmp/efs_now_sdf*.img`.
   **Back up `modem_fs1`/`modem_fs2` before writing anything.**
3. **Compare against a healthy Android boot.** `preboot/` and `postboot/` hold
   EFS snapshots from before/after Android boots — diff them for what qcril
   writes that we do not.
4. If ONLINE proves unnecessary, stay in mode 5 (RF already reports −57 dBm
   there) and attack `NOT_PROVISIONED` directly.

### 4.3 Known dead ends (do not repeat)

- `NAS 0x45` / `WDS 0xAF` encodings are already correct — different values (0, 1,
  2, u32 vs u8) do not change `NOT_PROVISIONED`.
- `UIM 0x00` reset, deactivate→activate cycle, and `session_type` 1…12: no effect
  or actively harmful (2 and 10 clear `primary`).
- `NAS` manual register → `DEVICE_UNSUPPORTED`, network scan → `INTERNAL`,
  attach/detach → `NO_EFFECT`.
- PDC message ids outside `0x20…0x28` all return `0x39` (unknown); there is no
  QMI "auto-select" message — that is the EFS item in §4.2 step 2.
- Scanning `NAS`/`DMS`/`UIM` ids with **empty payloads** is safe, but a `SET`
  message fired during an ONLINE transition is what tends to trip the crash.

---

## 5. Gotchas on this platform

- `msgid` arguments must be `0x`-prefixed — bare `45` is parsed as decimal 45.
- Payload hex must contain **no spaces** (`hexbytes()` stops at the first one).
- `qrtr_dump` needs a node argument: `qrtr_dump 0`.
- DMS re-registers on a new port after every SSR (seen 71 → 66 → 67 → 70 → 69),
  so resolve ports before every batch.
- PowerShell eats `$(...)`, `$?` and quotes — push a script and run it on the
  device instead of inlining device shell.
- `adb kill-server` breaks a running command chain; run it separately.

---

## 6. Golden sequence from a healthy Android boot (NEW 2026-12-14, strace)

> Captured on the device in **system mode** by stracing `qcrilNrd` through an
> airplane-mode off→on→off cycle. Raw trace: `E:\MiMoProject\mix4-twrp\qcril_trace.txt`
> (253 KB), parsed timeline: `qcril_timeline.txt`, payloads: `qcril_payloads.txt`
> (parsers: `parse_qcril_trace.py`, `dump_payloads.py` in the same folder).
>
> This is the **ground truth for what arms NAS** — the sequence §3/§4 were missing.

### 6.1 The arm burst (sent immediately after DMS ONLINE, all SUCCESS)

qcril's healthy order after `DMS 0x2E` (airplane off at 11:49:41):

| # | Service | msgid | request TLVs (hex, no header) | note |
|---|---|---|---|---|
| 0 | DMS | `0x2d` | *(empty)* | get mode first (was `01` LOW_POWER) |
| 1 | DMS | `0x2e` | `01010000` **+ `1005000000000000`** | **19-byte full message** — mode=0 plus a 5-byte TLV 0x10 of zeros. §4.1's crash used only the 4-byte form! |
| 2 | NAS | `0x02` | `12010001` | never sent in §3 |
| 3 | NAS | `0x70` | `0108000700000100000000` | never sent in §3 |
| 4 | NAS | `0x03` | `100100011301000014010001150100011701000118010001190100001a0100001e0100001f0100012201000024010001270100012c01000030010000380100014c0100004d010000` | 18 boolean TLVs = indication registration |
| 5 | NAS | `0x75` | `01010001` | never sent in §3 |
| 6 | NAS | `0xcc` | *(empty)* | response carries `10 01 00 00` |
| 7 | NAS | `0x4d` | *(empty)* | state poll; second reply flips `27 04 00 00→01` |

Then `NAS 0xac` / `0x31` answer **err 74** for ~1 s (subscription not ready —
**transient and normal**, seen even in the healthy system), `0x43` answers
err 13, and within ~1 s serving system / home network fill in with 46011/CT.

**Working hypothesis:** the §3 sequence (UIM 0x38 → WDS 0xAF/0xB0 → NAS 0x45)
binds subscriptions but never runs this arm burst, so NAS stays
`NOT_PROVISIONED (0x10)` on `0x25`. Retry err 74 per the plan doc (60×750ms).

### 6.2 Exact DMS 0x2E payload (crash suspect)

```
qcril:  01 01 00 00  10 05 00 00 00 00 00 00      (19 bytes with header)
ours:   01 01 00 00                                 (4 bytes — §4.1 crashed)
```

TLV 0x10 len=5 value=0000000000 — replicate exactly before concluding the
ONLINE transition is inherently unsafe on this firmware.

### 6.3 Other never-tried messages (later stages, for completeness)

- `UIM 0x34` (52 B, at +3 s after attach starts) — not the arm, housekeeping
- `WDS 0x27` (106 B) before dial — carries APN profile text
  `ctnet@mycdma.cn` / `vnet.mobi` / `ctnet` — qcril writes/ensures the APN
  profile before `WDS 0x20 StartNetworkInterface`
- `DMS 0x73`/`0x74` — battery/packet-count housekeeping
- `NAS 0x41`, `0x63`, `0x4f`, `0x6c` — GETs (signal/plmn state), poll after attach

### 6.4 Revised experiment order (safer than §4.2)

1. Bring-up per §3 + binds (UIM 0x38 only if `primary` is still `0xffff`)
2. **Send the NAS arm burst only** (rows 2–7, same socket as the NAS 0x45
   bind) — no DMS 0x2E yet, so no crash risk
3. Poll `NAS 0x25` (retry err 74) — if SUCCESS, the hypothesis is confirmed
4. Only then try `DMS 0x2E` with the **full 19-byte payload** for ONLINE
5. Then the §4.2 data-path steps (plan doc Phase B: DPM/WDA SetDataFormat,
   WDS 0xa2/0x4d, StartNetworkInterface with the APN profile)

### 6.5 Corrections to earlier readings

- `NAS 0x44` showing `000 00` happens in the **healthy system too** — it is
  not evidence of "modem never hands NAS the IMSI". The real signal is
  `NAS 0x25` → `NOT_PROVISIONED` vs SUCCESS.
- `DMS 0x2E ONLINE + primary=0x0001` **coexists fine in the system** — the
  §4.1 crash is specific to the custom bring-up path/payload, not an
  inherent state conflict.

### 6.6 Experiment results (recovery, 2026-12-14, scripts `/data/local/tmp/cell_p1.sh` / `cell_p2.sh`)

**Phase 1 — arm burst in mode 5, no DMS 0x2E (zero crash risk):**
- Bring-up, UIM 0x38, WDS 0xAF/0xB0, NAS 0x45 bind: all SUCCESS
- All six arm messages (`0x02/0x70/0x03/0x75/0xcc/0x4d`): **SUCCESS**, crash# stayed 0
- `NAS 0x24` improved vs §4: now `TLV 0x01 = 02 02 02 00 01 00` (was `srv_status = 0`)
- **`NAS 0x25` still `err=0x10 NOT_PROVISIONED`** (6 polls, 1 s apart)
- ⇒ the arm burst is **necessary but not sufficient while mode = 5**

**Phase 2 — DMS 0x2E with qcril's exact 19-byte payload:**
- `0x2e:010100001005000000000000` → immediate reply **SUCCESS**
- **Modem SSR'd anyway** (crash# 0 → 1); the post-transition mode query got no
  answer; after restart `0x25` still NOT_PROVISIONED (binds/primary reset)
- ⇒ the §4.1 crash is **not a payload problem**: the 5→0 ONLINE transition
  itself dies in this bring-up context, deferred until L2/RRC setup
  (matches `enl2_dl`). qcril's system-side success uses **mode 1→0**
  (airplane cycle), never 5→0.

**Revised next steps (in order):**
1. **§4.2 item 1**: clear PDC selection (`0x23 SetSelected` `01010000`) →
   re-run ONLINE → if the crash stops, the CT MBN is the trigger; then pick
   a matching/stock MBN or let `mcfg_autoselect_by_uim` run
2. Try a mode ladder instead of 5→0: `0x2e` to mode 1 (LOW_POWER) first,
   then mode 0 — mirrors the system's 1→0 path
3. Test the **stock kernel modem boot**: reboot recovery, start ONLY
   `tftp_server` + `rmt_storage` (no `modem_loader.ko`), wait, and check
   `DMS 0x2D` — if the kernel PIL path yields mode 0 directly, the whole
   custom-loader detour (and its mode-5 state) may be avoidable

### 6.7 Round-2 experiment results (2026-12-14, continued)

**Breakthrough — `NAS 0x25` is a MODE issue, solved twice:**
Time-series (mode + 0x25 + crash# sampled together) shows:
```
t1-t4: crash=N  mode=00(ONLINE)  0x25=[00 00 00 00]  ← SUCCESS
t5:    crash=N+1                ← modem dies ~4-6 s after ONLINE
t6+:   mode=05  0x25=[01 00 10 00]  ← relocked after SSR
```
`NOT_PROVISIONED` clears at mode 0 **with only client binds + arm burst**
(no UIM 0x38 needed for the query). Reproduced twice.

**Corrections to §4.1:**
- The crash is NOT in the 0x2E transition: mode 0 holds stably for 4–6 s.
  It fires during the **auto-attach** that follows (matches `enl2_dl`).
- "0x2E while primary=0xffff → safe" was a premature observation — the
  delayed attach crash hits that path too (Path X, no UIM 0x38 at all).
- 5→0 and 1→0 both crash; UIM 0x38 presence irrelevant; qcril's 19-byte
  payload irrelevant. The attach itself is what breaks.

**Excluded this round:**
- `ipa_loader.ko` — **do not use.** `CONFIG_IPA3=y` (IPA built into the
  kernel), so the module is redundant; both recovery deaths this round
  followed its insmod. `modem_loader.ko` (PIL `subsystem_get_with_fwname
  ("modem")`) is the correct and needed loader.
- Stock-kernel modem boot without `modem_loader.ko`: no QRTR services in
  24 s (RFS daemons start too late for the kernel's early modem boot) —
  the custom loader reload after RFS is required.
- `rmnet_*` modules: already loaded by Skyward's module loader.

**PDC tooling — what works and what is blocked:**
- `pdc_probe <node> <port> [type]` works: `0x20` register **first**, then
  `0x22` GetSelected (reply comes as an **indication**). Current selection
  still = `b4ab0f078ea2cbf2acc800fe21944ce04c225db6` (CT MBN, EFS-persisted).
- GetSelected request bytes (straced): `01040000000000` + **`20040001000000`**
  — the second TLV is type **0x20**, not 0x10 as §2.2 wrote.
- `pdc_load` = register + `0x26` LoadConfig chunks only — it does **not**
  send 0x23/0x27 (strace-verified, exit 0). Select/activate are separate.
- **`0x23` SetSelected remains unsolved**: `01150014<id>` (the §2.2
  payload) and 8 structural variants all return MALFORMED (0x01); a
  no-idlen variant returned 0x13. Register-first does not help. Next:
  strace `qcrilNrd` across a **boot** (it may emit the real 0x23 at SIM
  init), or reverse `pdc_qmi_idl_service_object_v01` TLV layout from
  `/vendor/lib64/libqmiservices.so`.
- New tool: `pdc_set` (static aarch64, source `E:\MiMoProject\mix4-twrp\
  pdc_set.c`): `pdc_set <node> <port> clear|select <hexid>|setx <tlvhex>`
  — register + SetSelected + 6 s indication drain. Clear path ready once
  the payload is known; restore path = `pdc_load` + working select.

**Revised priority:**
1. Recover the real `0x23` bytes (boot-time qcril strace, or IDL reverse)
2. Then item 1 for real: clear selection → ONLINE → survival series
   (restore with `pdc_load <port> <ct_mbn> <id>` + select afterwards)
3. Item 2 (EFS `mcfg_autoselect_by_uim`) stays on the list — dump
   `modem_fs1/fs2` from system (root) and inspect the IMGEFS1 image

### 6.8 Round-3: qcril boot capture + five refuted hypotheses (2026-12-14)

**Boot-sequence capture (the big asset):**
- Straced `qcrilNrd` restart (kill + fast-attach, both pids): raw
  `E:\MiMoProject\mix4-twrp\qcril_boot.txt` (1.1 MB), parsed timeline
  `qcril_boot_timeline.txt`, payloads `qcril_boot_payloads.txt`.
- Full NAS/UIM/DMS/WDS boot msgid sequences extracted. Line format is
  `PID TIME call` (not time-first).

**Differences from our replay, found and tested:**

| # | Candidate | Evidence | Result |
|---|---|---|---|
| 1 | NAS 0x45 bind value: qcril sends `01010001`, we sent `01010000` | boot trace txn1 | tried both; no fix (0x25 polls work best with value0 per p3d) |
| 2 | NAS 0x70 payload: boot=`010800`+8 zeros (11B); our old=`07000001...` | boot trace | fixed in replay; no fix |
| 3 | NAS 0x03 indication register: boot version enables 7 more (19/1a/1e/2c/30/4c/4d=1) | boot trace | adopted; no fix |
| 4 | **NAS 0x127 `01010000` — Xiaomi/HYDRA custom msgid** (radio log: `xiaomi_extend_nvefs.c`, `g_hydra_qmi_client_id`; sent only at qcril startup, NOT during airplane re-attach) | boot trace t=+4s | sent in P9/P10; **still crashed** |
| 5 | WDS boot init: `0x94`, `0xa9:14010001`, `0xaf` value2→1, `0xa2` endpoint byte 01 vs 02 | boot trace | sent; no fix |
| 6 | Dead indication ports (short-lived qmi_seq sockets) | theory | **REFUTED**: `nas_hold` kept a registered NAS socket open through the crash |
| 7 | Missing modemst1 (sdf3) in recovery rmt_storage | fd compare | **ARTIFACT**: earlier `head -15` truncated the fd list; sdf3 IS open (p8 verified with RFS-first ordering) |
| 8 | RFS startup race (modem loads before rmt_storage binds) | theory | **REFUTED**: 3s RFS-first ordering still crashed (p8) |
| 9 | tftp_server cwd wrong (`/data/local/tmp` vs system's `/`) | fd/cwd compare | fixed to `/` in p10; **still crashed** |

**Crash character (refined):**
- Timing variance: 2–14 s after ONLINE (P6 with full faithful arm + holder
  survived ~14 s — longest; most runs crash ~2 s).
- Always `EX:kernel:0x0:enl2_dl:0x15c BADVA=0x0x CAUSE=0x7103` (NULL deref).
- Live dmesg captured (p7): SSR clean, RFS recovers instantly, no AP-side
  error preceding the EX line. `Ramdump: No consumers` — modem dump NOT
  collected (enable a consumer for forensics if needed).
- Autonomous: crash occurs even with NO traffic from us (between polls).

**Full payload reference now archived** (see files above): NAS 0x6c 106B band
SET, 0x03 boot-72B, dial WDS 0x20 61B (`ctnet@mycdma.cn` in TLV 0x17 —
not 0x14 as the plan doc said), 0xa2/0x4d prep, UIM boot reads (0x39 AID
queries etc. — qcril NEVER sends UIM 0x38), IMS(port101) 0x89 carries
`Xiaomi_MIX_4_OS1.0.8.0.UKMCNXM`.

**Next (in order):**
1. ~~**Full ordered boot replay**~~ — **DONE §6.9**: still crashes when
   the sequence includes `DMS 0x2E`; **survives without it**.
2. Enable modem ramdump consumer → capture the enl2_dl dump → identify the
   NULL pointer target (needs modem ELF + dump parser).
3. ~~IMS(port101) init messages~~ — included in replay v2 (§6.9); crash
   unchanged → not the missing piece.
4. Compare `init.kernel.post_boot.sh` and clock/regulator sysfs state
   recovery-vs-system around modem boot.
5. **NEW**: ONLINE with LTE attach suppressed (NAS 0x6c band mask without
   LTE / data-call disabled during mode 0) — test if enl2_dl is
   attach-specific.
6. **NEW**: stay mode 5 after the surviving no-0x2e replay; attack
   `NOT_PROVISIONED` with the wider v2 arm set (safe, no 0x2E).

### 6.9 Round-4 — QRTR table + full ordered replay (2026-12-14)

**QRTR service discovery solved** (was blocking unknown-port replay):
- Stock `/data/local/tmp/qrtr_lookup <svc_hex> [maxnode]` works in
  recovery. Query = 20 B `type=10 NEW_LOOKUP` to node0/port
  `0xfffffffe`, then listen for `type in {3,4}` SERVER broadcasts (our
  old HELLO used type=1 — wrong, no reply).
- Full live table: `docs/qrtr_servers_recovery.txt` (70 servers).
  Key ports (**move across SSR — always re-lookup**):
  | svc | name | port |
  |-----|------|------|
  | 0x01 | WDS | 60 |
  | 0x02 | DMS | 66–71 (varies) |
  | 0x03 | NAS | 56 |
  | 0x0b | UIM | 59 |
  | 0x24 | PDC | 25 |
  | 0x31 | IMSA | 27 |
- Boot-trace ports by msgid signature (session-local):
  `74=NAS, 78=WDS, 89=DMS, 88=UIM(0x38), 92=PDC(0x23/0x28),
  101=IMS(0x89 Xiaomi id), 18=IMS bulk 0x02`. Old `KNOWN` missed
  92/88/101; device `ports.txt` had stale `DMS 67` → round-3 had
  238 send fails.

**Replay v2** (`docs/replay_spec_v2.txt`, 1875 msgs / 24.4 s):
- Adds PDC 117 + IMS 74 + extra UIM/NAS vs round-3's 1506.
- `qmi_replay` now **counts drain replies** (round-3 `replies=0` was
  an accounting bug — replies arrive during send-phase drain).
- With `DMS 0x2E`: sent=1875 bad≈40–64 **drain_replies≈1820**, then
  **same enl2_dl crash**. All services answer (DMS/UIM/WDS/PDC/IMS RX).
- Time-slices 0–3/3–6/6–12 s survive alone; crash needs ONLINE window
  or the full sequence.

**Controlled isolation (key result):**
| variant | msgs | result |
|---------|------|--------|
| full replay v2 (with 0x2E) | 1875 | **CRASH** enl2_dl |
| full replay **minus all `DMS 0x2E`** | 1864 | **SURVIVED** (1860 replies) |
| mode ladder after no-0x2E (`0x2e`→1 then →0) | 5 | **CRASH** |
| single-service 12–14 s slices | ≤98 | survive alone (flaky) |

⇒ **Missing boot messages are NOT the root cause** (round-3 next-step #1
refuted). Crash is bound to the **ONLINE / auto-attach transition** after
bring-up (matches §6.7). Surviving bring-up without `0x2E` leaves modem
in mode 5 with services live — safe platform for mode-5 work or a
suppressed-attach ONLINE experiment.

**Tooling:** `qrtr_lookup` (stock), `identify_ports.py`,
`parse_ports.py`, `gen_replay.py` v2, `qmi_replay` (drain counter +
RX log), `slice_test.sh`, `ports_v2.txt`.


**Follow-up (same round, after §6.9 write-up):**
- After no-0x2E survive: mode=5, NAS 0x25 = NOT_PROVISIONED (0x10),
  NAS 0x24 = SEARCHING CDMA_1X_EVDO, SIM Ready. Official
  ecovery cellular --apn ctnet\ runs **without crash** but dial fails
  \QMI_ERR_70 (0x46)\ — same error as our WDS 0x20.
- Race mode0 → 0x25 within 1 s: **0x25 SUCCESS** with
  \mcc/mnc=460/11 name=CT\ (real China Telecom), still SEARCHING on
  0x24; WDS 0x20 again **err 0x46**; then enl2_dl crash. Window is real
  but dial needs REGISTERED (state=1), not just 0x25 SUCCESS.
- NAS 0x6c mode-preference CDMA-only (H2004100\) before mode0:
  **still crashed** — preference did not stop the attach/L2 path.
- Official cellular dial TLV uses **0x14 APN** + 0x19 dual-IP; boot
  payload uses **0x17 APN**; both give err 0x46 while SEARCHING →
  error is registration state, not APN TLV layout.

**Revised next:**
1. Get REGISTERED (state=1) inside the 4–6 s window — poll 0x24 every
   200 ms after mode0; dial the instant state=1.
2. If always SEARCHING→crash before REGISTERED: ramdump enl2_dl (next #2)
   or try mode0 with LTE+NR disabled via different 0x6c TLV set.
3. Investigate err 0x46 independently (may be APN type / profile / PDC
   MBN) once REGISTERED is achievable.


### 6.10 Round-4b — microdump, system window replay, PDC 0x23 still blocked (2026-12-14)

**Modem microdump captured** (`/dev/ramdump_microdump_modem`; enable
`/sys/module/subsystem_restart/parameters/enable_ramdumps=1`; hold the
device open across the crash — full `/dev/ramdump_modem` still reports no
consumer / rc=-32):
- File: `E:\MiMoProject\mix4-twrp\dump_micro.bin` (4352 B)
- Confirms: `MPSS.HI.4.3.c2-00125` `lahaina.genma1x`, thread `enl2_dl`,
  BADVA=0, offset 0x15c, PC=0xc0821af0 LR=0xd8abe0fc, full register +
  stack dump present. No modem ELF symbols on device (modem.b00… only).

**System mode0→dial window replayed verbatim** (417 msgs / 8.56 s from
`qcril_boot.txt` 14:21:48.869→57.432): still **CRASH** ~10 s in, never
`REGISTERED`, no rmnet. Window mix: UIM 274 + NAS 108 + WDS 24 + DMS 7.

**PDC 0x23 format progress:**
- Boot uses TLV **type 0x16, len 4, u32** (`16040001000000` / `…0200…` /
  `…0300…`) plus a 76-byte long form (TLVs 0x12/13/14/15).
- `pdc_set clear` type 0x01 → err 0x01; type 0x16 value 0 → err 0x11;
  long form → err 0x11. **Clear/deselect still unsolved**; CT MBN stays
  selected. Short-form select 1/2/3 also err 0x11 from our client.

**Registration never reaches state=1:** every mode0 run ends
`SEARCHING (state=2) CDMA_1X_EVDO (rat=2)` then enl2_dl crash in 2–14 s.
`0x25` does flip to SUCCESS (460/CT) inside the window. Dial while
SEARCHING is always `QMI_ERR_70 (0x46)` (official cellular too).

**Also tried (all still crash or fail):**
- System-like mode1→0 with TLV 0x10 + UIM 0x38 first
- mode1 soak 8 s then mode0
- NAS 0x6c CDMA-only (`1102004100`) before/during mode0
- Dial (WDS 0x20) before mode0
- Long 18 s window with dial at 6/9/12/15 s
- p77-style 0x21 flood to UIM and to NAS (NAS 0x21 → err 0x01)

**Port 77 identity still ambiguous** (boot): mixed UIM-like (0x76/0x47/0x39)
and NAS-like (0x20/0x21/0x24) msgids; NAS 0x20 empty on current NAS returns
`0102008000` (signal) — not the same TLV shape as boot port77 0x20.

**Revised next (blocking acceptance):**
1. Break SEARCHING→crash: modem ELF + microdump stack to symbolicate
   PC=0xc0821af0, or a working PDC clear (solve 0x23 TLV 0x16 value-0 /
   long-form) to drop CT MBN.
2. Environment diff recovery-vs-system (clock/post_boot/SELinux) around
   first mode0.
3. Only after state=1: official `recovery cellular --apn ctnet` for
   rmnet/IP acceptance.


### 6.11 Round-5 — user checklist executed (USIM switch + LTE force) (2026-12-14)

User diagnosis: CSIM-active CT card + no re-scan after mode pref = classic
"only CDMA" trap. Executed their order:

| Step | Result |
|------|--------|
| 1. DMS 0x2d/0x2e online | set `010100001005000000000000` → SUCCESS; **get 0x2d while online → err 0x3a** (get disallowed in mode0, not a fault) |
| 2. UIM GetCardStatus 0x2F | two apps: **CSIM** `a0000003431002…` (type4) + **USIM** `a0000000871002…` (type2). TLV 0x11=`020202` |
| 2b. **UIM 0x38 USIM switch** | **SUCCESS** with handoff §2.1 payload `01020000011012000110a0000000871002ff86ff0389ffffffff` (session_type=0 + USIM AID). System-boot TLVs `15010001…` → our client err 0x11 (wrong payload for this purpose — that set is something else) |
| 3. NAS 0x33 mode=LTE | **SUCCESS**; GET 0x34 confirms `TLV 0x11 = 0010` (LTE-only). Separate TLVs required (`1102001000` then `19010000`); combined hex → err 0x01 |
| 4. offline→online rescan | mode2/mode0 set SUCCESS; **0x24 stays state=2 rat=0x02 (CDMA_1X_EVDO)** for 15+ s |
| 5. NAS 0x3C scan / 0x3D register | **err 0x47 / 0x5e** in mode5 and mode0 — dead ends (system boot never sends 0x3C/0x3D either; it relies on auto-attach after mode 1→0) |
| PDC | 0x20 register SUCCESS; **0x27 Activate SUCCESS** + indication; **0x23 SetSelected still fails** (handoff `01150014<20B>` → 0x01; boot `16040001000000` → 0x11) |

Official `recovery cellular` (built-in set_online + wait_registered) now reports
**`not registered in time: SEARCHING CDMA_1X_EVDO`** (was opaque ERR_70 at dial).
Still `enl2=2` on ONLINE; no rmnet.

**Takeaway:** USIM switch works but does **not** move RAT search off CDMA.
LTE mode_pref is stored (0x34 readback) but serving system stays HDR/CDMA.
Auto-attach after ONLINE still hits `enl2_dl` (often after USIM primary=0x0001
is set — matches §4 crash matrix ONLINE×primary). Scan/register msgs unused by
system qcril. Next: why auto-attach crashes with primary bound (system does
mode1→0 with a message set we may still be missing), or ramdump symbolicate
PC=0xc0821af0, or MBN SetSelected format.


### 6.12 Round-5b — PLMN 460/11 set, fast-dial race, still SEARCHING (2026-12-14)

**NAS 0x44 with PLMN works** (payload `010400cc010b001001000115010008`):
reply includes `CHN-CT` / `46011` — modem accepts China Telecom home PLMN.

**NAS 0x4d / 0x43 / 0x4e** return rich system-info including ASCII `46011`
and TLV `0x19` starting `01 04 01 02…` (possibly state=1 hint) — modem knows
the CT network. Unsolicited `0x4e`/`0x51` indications also carry this data.

**Fast-dial race** (mode0 → PLMN → WDS dial within 1.5 s): prep all SUCCESS;
`0xaf` SUCCESS; **`0xa2` often err 0x03**; **`0x20` still err 0x46**;
`enl2=2`. `reg_dial` poll saw only short n=14 replies (query answers lack
TLV 0x01 — only **indications** carry serving-system TLV); never state=1.

After one SSR, **`sim=Absent`** until re-init — always re-run bring-up after
crash.

**Still blocked:** state stays SEARCHING CDMA_1X_EVDO; dial 0x46; enl2 crash.
USIM bind + PLMN + LTE pref + PDC activate all succeed but do not produce
REGISTERED. Next: parse indications (type 0x04) for state, or symbolicate
enl2_dl, or find the missing mode1→0 message set.


### 6.13 Round-5c — state=2 is stable; 0x4d TLV0x19=1 is not WDS-ready (2026-12-14)

- \s24_dial\: poll NAS 0x24 TLV01 for 20 s after ONLINE — **st stays 2** the
  whole window (never 1/5); dial → **err 0x46**; then enl2 crash.
- \d4_dial\: 0x4d TLV0x19 first byte hits **1 at t=600 ms** (n=165, contains
  46011) but WDS still **0x46** — that byte is **not** registration-ready.
- Sometimes ONLINE+SEARCHING is **stable ≥12 s without crash** (ind_dial);
  crash is a separate intermittent fault, not the only blocker.
- Prep chain all SUCCESS: USIM 0x38 AID bind, NAS 0x33 LTE, NAS 0x44 CHN-CT,
  NAS 0x45. Serving system remains SEARCHING CDMA_1X_EVDO.

**Conclusion:** configuration is as good as we can make it from QMI; the modem
simply never completes registration in recovery. Remaining levers: enl2
symbolicate, environment diff vs system, or MBN/EFS.


### 6.14 Round-5d — correct NAS msgids, long CDMA wait, WDA format still blocked (2026-12-14)

**Msgid corrections:**
- **0x32 = InitiateNetworkRegister** (not 0x3D). Empty/`01010000` (automatic)
  and manual variants all return SUCCESS but **do not change state**.
- **0x31** (scan?) → err **0x4a**; 0x3C/0x3D were wrong ids (0x47/0x5e).
- 0x34 readback sometimes shows mode_pref **0x007f** (all modes) after stray
  0x33 probes — re-assert LTE-only before ONLINE.

**Long CDMA wait (no USIM switch, 40 s after ONLINE):**
- First ~8x `0x24`: state=2 with full CT (460) data
- Then **`0x24` → err 0x29 (41)** repeatedly → **enl2 crash**
- Never state=1; final regstate still SEARCHING CDMA_1X_EVDO

**WDA SetDataFormat (svc 0x1a port62):** msgids 0x20/0x21/0x22/0x30 exist
(err 0x01 = malformed) but no payload variant accepted yet. 0x00/0x01/0x10
→ 0x47 unknown.

**Takeaway:** automatic register is accepted but inert; modem either stays
SEARCHING or dies with 0x29+enl2. Still no REGISTERED → no dial → no rmnet.


### 6.15 Round-5e — WDA SetDataFormat found on svc 0x2b; order matters (2026-12-14)

**WDA SetDataFormat lives on svc `0x2b` port 1** (not 0x1a):
payload `10010000110100011201000013010000` → **SUCCESS** + indication
`04010020000000`. (Probe across all ports; 0x1a returned malformed.)

**Order is critical:**
- WDA format **before** `DMS 0x2e` ONLINE → **mode0 fails err 0x3c (60)**;
  subsequent NAS sends get `errno` (glink may wedge → `reboot recovery`).
- mode0 **alone** (no WDA): can hold **14 s+ SEARCHING without enl2**
  (baseline run). Short `0x24` form `020202000100`.
- WDA format **after** ONLINE: format OK, but follow-on NAS/WDS often get
  no replies in the same batch.

**CDMA-only pref (`1102004100`) + ONLINE:** **enl2=0 for 20 s** (LTE L2
path avoided) but still `state=2`, short responses without 460 data — no
CDMA cell completes registration (likely no usable CDMA network).

**Implication:** `enl2_dl` crash tracks **LTE/all-mode attach**, not ONLINE
itself. CDMA-only avoids the crash but cannot register. Need either a safe
LTE attach (data-format/order fix) or another way to PS-attach.

**Ops:** QRTR/glink can enter D-state (`__qcom_glink_send`) after bad
sequences — `kill -9` fails; `recovery reboot recovery` clears it.


### 6.16 Round-5f — dial 0x46 is "not registered"; profiles exist; 0xa2 always 0x03 (2026-12-14)

**WDS dial variants (boot17 dual/v4, official14 dual/v4, profile-id forms):
all → QMI_ERR_70 (0x46)** while state=2. Profile does not matter.

**WDS profiles already present:** `0x2a` lists types 1–4; `0x2b` type1/id1
returns **351 B including APN `ctnet` / `ctnet@mycdma.cn`** (`TLV 0x14/0x1b`).
So 0x46 is **not** "missing profile".

**WDS 0xa2:** system TX uses TLV0x11 last byte **0x03 then 0x02** (ours was
0x01) and is sent **before** 0xaf. On this modem both 0x03 and 0x02 still
return **err 0x03 (INTERNAL)**; 0xaf and 0x4d succeed.

**Order at system dial (boot 14:21:57):** profile queries 0x2a/0x2b →
0xa2(…03)+0xaf → 0x4d(04 and 06) → **0x20 twice** (inline APN, then a
second form with TLV 0x16=0 / 0x19=04) → 0x2d settings.

**Mode after SSR resets to 5** — always re-set ONLINE before dial.
Immediate mode0 → dial still 0x46 (state=2).

**Conclusion:** 0x46 is registration gating. Getting `state=1` remains the
single blocker for `recovery cellular` acceptance.


### 6.17 Round-5g — NAS 0x31 is network scan; system shows registered cells (2026-12-14)

- System TX for **NAS 0x31 = empty**; RX mostly **err 0x4a** (busy) but
  **some succeed n=43**: TLV01 = `01 08 7a 00 3a 07` / `01 0c fa 00 3a 07`
  — **state=1**, last byte **0x0c = NR5G** (matches handoff ONLINE signature).
- So **system does complete registration**; scan results carry state=1.
- Our 0x31 after mode0: often err 0x03/0x4a; a burst of probes during ONLINE
  **crash-looped the modem (enl2 count=8)** — do not spray SETs while ONLINE.
- Profiles exist (ctnet); dial still 0x46 until state=1.
- **Single blocker remains: get state=1 in recovery without crashing.**


### 6.18 Round-5h — mode 1→0 is safe; arm + 0x27=01; still state=2 (2026-12-14)

**What changed this round**

1. **Same-socket bind was missing in scan_dial** — prep bound NAS/WDS on
   qmi_replay socket; scan_dial opened a new one. Fixed: mode0 → 0x45 →
   0xaf on one fd. (0x20 register still MALFORMED 0x01 — system uses
   0x02/0x03 arm instead.)

2. **System path is mode 1→0, not 5→0.** DMS 0x2e mode=1 (LOW_POWER)
   first, then mode=0. Reproduced: mode5 → mode1 SUCCESS (reads 01) →
   mode0 SUCCESS (reads 00), enl2_after_mode0=0. No SSR on 1→0.

3. **Arm burst after mode0:** 0x02/0x70/0x03/0x75/0xcc/0x4d. Right after
   mode0, 0x02/0x70 return EAGAIN — retry. By try 2, 0x4d TLV 0x27
   flips 00→01 (subscription ready). Poll until 27 04 00 01.

4. **When arm completes cleanly, 0x24 gains PLMN:** TLV 0x12/0x27 =
   cc 01 0b 00 00 (46011), TLV01 becomes 02 02 02 02 01 08.
   Flaky if arm only partly retried.

5. **0x4d after good mode0+arm** carries ASCII 46011 in TLV 0x19/0x5f.

6. **Still never state=1:** 45s poll + 0x32 SUCCESS + 0x31 (err 0x4a)
   → still st=2, dial 0x46, enl2_total=0 (stable). 0x25 stays
   NOT_PROVISIONED (0x10) / EAGAIN.

7. **Mode is not sticky:** after idle seconds DMS 0x2d reads 5 again
   even with enl2=0. Keep a NAS poll loop (system spams 0x43/0xac/0x4d).

**Open hypothesis for state=2**

- System activates both UIM apps via 0x39 (CSIM then USIM); we only ran
  USIM 0x38. Dual-bind is the next lever.
- System also sends NAS 0x33 TLV 1d0800ffffffef00000000 (not just
  mode_pref 1102001000).
- Continuous heartbeat 0x43/0xac may be required while searching.

**Scripts:** run_mode10.sh, scan_dial.c (skip mode0 if already ONLINE;
same-socket binds; 0x32 then long 0x31).


### 6.19 Round-5i — dial can return SUCCESS; tool loss / modem stuck (2026-12-14)

**Wins**
- Same-socket `scan_dial`: mode check → **mode1 then mode0** if mode=5 (system path).
- Arm after mode0 with EAGAIN retry → **0x4d TLV 0x27 = 01** reliably by try 2.
- When arm is clean, **0x24 carries PLMN 46011** (TLV 0x12/0x27 = `cc 01 0b 00 00`).
- **WDS 0x20 dial once returned res=0 err=0** (SUCCESS) while NAS still st=2 —
  but **enl2 SSR immediately after**; no rmnet; WDS 0x21/0x2d then lose handle.
- `0x32` SUCCESS does not move state. `0x31` still err 0x4a.

**Failures / traps**
- **WDA SetDataFormat after ONLINE** (svc 0x2b port 1): reply OK but **DMS/NAS
  stop answering** (qmi_replay stuck D-state). Do **not** send WDA while ONLINE
  until order is re-verified.
- **CSIM UIM 0x38** (AID `a0000003431002...`) → **err 0x03**; USIM still works.
- **Mode is not sticky**: idle seconds → DMS mode reads 5 again (enl2=0).
  Heartbeat `0x4d/0x43/0xac` added to poll loop.

**Tooling loss after `recovery reboot recovery`**
- `/data/local/tmp` wiped: **`modem_loader.ko`, `qmi_seq`, `qmi_q7`, `qmi_ind` gone**;
  host copies also missing. Sources still: `scan_dial.c`, `qmi_replay.c`, `qrtr_enum.c`.
- Rebuilt `modem_loader.ko` via `modem_loader.c` + `mkko.py` (CRC from
  `adsp_loader_dlkm` `module_layout=0x1e5b7ab7`, `subsystem_get_with_fwname=0x212d5362`).
  Load fails: **`disagrees about version of symbol module_layout`** — and **stock
  `apr_dlkm.ko` fails the same way** with flags=0; `finit_module` flags=3 also
  **ENOEXEC** for stock `clk-dummy.ko`. Module loading is currently broken in
  this recovery (rmnet_* still up from boot).
- **unbind/bind `subsys-pil-tz`**: `Unable to request proxy unvote IRQ: -16`
  (known IRQ conflict). **modem left OFFLINING / device unbound.**

**Next (in order)**
1. Restore a loadable `modem_loader.ko` (or fix finit_module ENOEXEC) → modem ONLINE.
2. Keep mode1→0 + arm until `0x27=01` + PLMN in 0x24; heartbeat during wait.
3. Re-test dial **without** WDA; if SUCCESS again, immediately poll WDS 0x22 +
   rmnet before enl2 (tight loop in `scan_dial`).
4. Do not unbind `subsys-pil-tz`; do not WDA while ONLINE; avoid recovery reboot
   unless tools are pushed again.


### 6.20 Round-5j — state=1 REGISTERED achieved; dial still 0x46 (2026-12-15)

**Breakthrough: modem + IPA in recovery**

1. **`start_modem.ko`** = copy of flat `adsp_loader_dlkm.ko` with:
   - `.rela.text` ADR/ADD addends `0x2d7`("adsp") → `0x22f`("modem") at
     r_offset 0x604/0x608/0x64c/0x650
   - module name → `start_modem` (modinfo **and** `this_module` name)
   - Load: `rmmod adsp_loader_dlkm`; `insmod start_modem.ko`;
     `echo 1 > /sys/kernel/boot_adsp/boot`
   - Result: **modem ONLINE**, DMS up (port varies 66–71).
   - Custom non-CFI `modem_loader.ko` calling `subsystem_get_with_fwname`
     **panics** (CONFIG_CFI_CLANG=y). Reuse CFI-valid adsp_loader code.

2. **IPA must be ONLINE** or WDS dial crashes `enl2`. After modem up,
   IPA often sits OFFLINING; firmware sysfs fallback shows
   `/sys/class/firmware/ipa_fws.b0x`. Opening/listing that path (or waiting)
   completed load → **`ipa_fws` ONLINE + `rmnet_ipa0` appears**.
   With IPA up, dial no longer SSRs (enl2=0).

3. **`NAS 0x24` state=1 REGISTERED** after start_modem + prep
   (UIM 0x38, mode LTE, PLMN 46011, 0x45 bind) + mode1→0 + arm
   (`0x02/0x70/0x03/0x75/0xcc/0x4d`). Official:
   `recovery cellular --regstate` → **`sim=Ready REGISTERED CDMA_1X_EVDO`**.

4. **Dial still `QMI_ERR_70 (0x46)`** even at state=1:
   - Official `recovery cellular --apn ctnet` → same 0x46
   - TLV 0x14 (skyward), 0x16/0x17 inline APN, profile id forms — all 0x46
   - WDS 0xaf bind SUCCESS on same socket; 0xa2 still err 0x03
   - Serving TLV01 = `01 02 01 02 01 08` (state=1); skyward names it
     `REGISTERED CDMA_1X_EVDO` (byte1=0x02 may be true_service not RAT)

**Open for 0x46 with state=1**
- PS/data registration may still be down while CS is up (CDMA vs LTE).
- Force LTE-only attach; confirm RAT byte is 0x0d; retry dial.
- WDS data-call specific setup (0x2d settings, IP family IPv4-only).
- Do **not** unbind subsys-pil-tz; do **not** WDA while ONLINE.

**Recipe (recovery)**
```
insmod start_modem.ko; echo 1 > /sys/kernel/boot_adsp/boot  # modem+wait ONLINE
# wait/list /sys/class/firmware until ipa ONLINE + rmnet_ipa0
prep: UIM 0x38, NAS 0x33 LTE, 0x44 PLMN, 0x45 bind
DMS mode1 then mode0; arm 0x02/70/03/75/cc/4d
# state=1; dial still 0x46 — next lever
```


**System dial window (14:21:57) vs ours — still 0x46 at state=1**

System before successful `WDS 0x20` (RX SUCCESS + handle):
- `NAS 0x44` PLMN last byte **`0c`** (ours usually `08`)
- `NAS 0x41`, `NAS 0x03` variants
- **`WDS 0x4a` `010300000001`**
- **`WDS 0xa2` SUCCESS** — **ours always err 0x03**
- `WDS 0xaf` SUCCESS; `WDS 0x4d` with `01010004` / `01010006`
- `WDS 0x22`; `NAS 0x6c`; profile sweep `0x2a/0x2b`
- Then `0x20` form1 (`16=3`+APN) and form2 (`16=0`)

Our exact replay of that list still **0x46**. `0xa2` still **0x03**.

**0x31 now succeeds** (`n=43`, TLV01=`01 08 7a 00 3a 07` state=1).

**Recovery recipe (modem up + state=1):**
1. `insmod start_modem.ko` → `echo 1 > /sys/kernel/boot_adsp/boot`
2. Wait modem ONLINE; complete IPA firmware → `rmnet_ipa0`
3. UIM 0x38 + NAS LTE/PLMN/0x45; DMS mode1→mode0; arm `0x02/70/03/75/cc/4d`
4. `recovery cellular --regstate` → **REGISTERED**; dial → still **QMI_ERR_70**

**Next lever for 0x46:** make `WDS 0xa2` SUCCESS; or PS/data bearer down while CS state=1 (CDMA vs LTE).


**6.20b — 0x46 root cause lead: true_service_status stuck at 2 (2026-12-15)**

`NAS 0x24` TLV01 = `01 02 01 02 01 08` (6 bytes):
- byte0 = **srv_status = 1** (CS REGISTERED) — matches `state=1`
- byte1 = **true_service_status = 2 (SEARCHING)** — **PS/packet service never attaches**
- byte2 = preferred_data_path = 1
- rest: `02 01 08` (rat-ish / band)

`GetSysInfo 0x4d` TLV 0x14 = `02 00 00` (also looks like data reg SEARCHING).

`0x31` scan still succeeds (cell visible; 0x43 shows LTE-like EARFCN 408 / 1850 MHz)
but true_service stays **2** for 30s+ across mode1→0 cycles, manual `0x32`,
mode_pref reset, heartbeats (`0x41/43/4f/63/6c`), UIM re-`0x38`.

Dial `WDS 0x20` → **0x46** whenever true_service=2. Empty APN / profile /
system-exact TLVs all 0x46. `0xa2` still err 0x03 (system gets SUCCESS).

`rmnet_ipa0` was UP then **operstate=down** later — bring up before dial.

**Next:** complete **PS/data attach** (true_service 2→1), not CS register.
Levers: LTE-specific attach TLVs on `0x32`; confirm mode_pref applies after
mode0; check if recovery RF/MBN blocks EPS attach; respond to NAS type-0x04
if any are requests; UIM 0x39 dual-AID activate like system port77.


**6.20c — IPA bring-up attempts; arm crashes without IPA (2026-12-15)**

**IPA firmware location (correct):**
- `/vendor/firmware/ipa_fws.{mdt,elf,b00-b04}` ← **use this**
- NOT `/vendor/firmware_mnt/image/mlipay.*` (wrong image → pil rc=-22)
- Set `echo -n /vendor/firmware > /sys/module/firmware_class/parameters/path`

**start_ipa.ko** (copy of adsp_loader, name/driver/sysfs patched):
- module `start_ipa`, driver `ipa-loader`, sysfs `/sys/kernel/boot_ipa`
- rela addends → `ipa_fws` string (0x33c) for with_fwname + 3rd subsystem_get
- Load: `insmod start_ipa`; `echo ipa-loader > .../driver_override`;
  `echo soc:qcom,msm-adsp-loader > /sys/bus/platform/drivers_probe`
- Creates `boot_ipa`; `echo 1 > boot_ipa/boot` reaches PIL:
  `ipa_fws: loading ...` then **kernel panic / reboot to system** (even with
  correct `/vendor/firmware` path). `adsp_load_fw: pil get failed` logged.

**Crash matrix (recovery, no IPA):**
| step | result |
|------|--------|
| start_modem + boot_adsp | ✅ modem ONLINE, stable |
| prep (UIM/NAS/PLMN/0x45) | ✅ all SUCCESS |
| DMS mode1→mode0 | ✅ SUCCESS, enl2=0 |
| **arm 0x02/70/03/75/cc/4d** | ❌ **reboot to system** |
| dial | n/a (need arm first) |

⇒ **arm after mode0 requires IPA** (or crashes). dial also requires IPA.

**Recipe order (updated):**
1. start_modem → modem ONLINE
2. **IPA first** (still unsolved — boot_ipa panics)
3. then prep → mode1→0 → arm → state=1 → dial

**Next:** why `pil_boot ipa_fws` panics (image format? CFI? device context);
or find non-panic IPA start (ipacm needs libhardware_legacy at
`/mnt/system/system/lib64`).


**6.20d — IPA firmware path correction; pil_boot still panics (2026-12-15)**

- Real IPA image: **/vendor/firmware/ipa_fws.{mdt,elf,b00-b04}** (root-readable).
  Set irmware_class path=/vendor/firmware before trigger.
- mlipay.* in firmware_mnt is **wrong** image (pil rc=-22).
- Dual start_modem (with_fwname→ipa_fws, subsystem_get→modem) + correct path
  + boot_adsp: **still reboots to system** (panic during pil_boot).
- start_ipa.ko + drivers_probe creates boot_ipa; write also panics.
- **arm after mode0 without IPA also reboots to system.**

**Stable recovery path (no IPA):** start_modem → prep → mode1→0 OK;
arm/dial **require IPA first**. IPA start remains the blocker before PS/dial.

**ipacm:** needs LD_LIBRARY_PATH=/mnt/system/system/lib64:...; blocks in
ipa3_ioctl while ipa_fws OFFLINING (chicken-egg).


**6.20e — Stable path without IPA: arm(mode5) + CDMA-only mode0 (2026-12-15)**

| step | LTE mode0 | CDMA-only mode0 (0x33=1102004100) |
|------|-----------|-------------------------------------|
| boot start_modem (modem-only ko) | ✅ | ✅ |
| prep UIM/NAS/PLMN/0x45 | ✅ | ✅ |
| **arm in mode5 BEFORE mode0** | ✅ 0x27=01 | ✅ 0x27=01 |
| mode0 | ❌ crash→system (no IPA) | ✅ **enl2=0** |
| wait 40s + 0x31/0x32 | n/a | state stays **2** |
| LTE pref while ONLINE | ❌ crash | ❌ crash |
| dial | n/a | not tried at state=2 |

**Rules:**
- Use **modem-only** start_modem.ko (all rela addends→0x22f). Dual/ipa variants panic.
- **Arm before mode0** (mode5), not after.
- **CDMA-only** mode0 is the only stable ONLINE without IPA.
- IPA still required for LTE attach / real data; IPA pil_boot via adsp_load_fw panics.

**Next:** longer CDMA wait for state=1; or solve IPA without adsp_load_fw
(ipacm + LD_LIBRARY_PATH; firmware at /vendor/firmware/ipa_fws.*).


**6.20f — Dial QMI SUCCESS without IPA; IPA start panics all paths (2026-12-15)**

**Dial breakthrough (CDMA-only ONLINE, no IPA):**
- After arm(mode5)+CDMA mode0, `WDS 0xaf` + system-form `0x20` returns
  **n=303, result=SUCCESS** (reproducible), TLV01 17B with call params.
- **No `rmnet_data*`** — IPA must be up to create the netdev.
- Official `recovery cellular --apn ctnet` still **0x46** (it requires
  state=1 first; we stay SEARCHING; may also use different socket/TLVs).

**IPA start — every path panics (reboot to system):**
| method | result |
|--------|--------|
| start_ipa + boot_ipa + /vendor/firmware | panic |
| dual start_modem (with_fwname=ipa) + boot_adsp | panic |
| start_ipa_init (init calls subsystem_get_with_fwname) | panic on insmod |
| last-call-only IPA (0x64c→ipa) + boot_adsp | panic |
| ipacm + LD_LIBRARY_PATH | ioctl blocks; IPA stays OFFLINING |

**Stable recovery recipe (no IPA):**
```
insmod start_modem.ko; echo 1 > boot_adsp/boot   # modem-only ko, addends→0x22f
prep (UIM/NAS/PLMN/0x45) → ARM in mode5 → CDMA mode0 (1102004100)
# enl2=0, arm SUCCESS, 0x27=01; state stays 2; dial may return n=303 SUCCESS
# but no rmnet without IPA
```

**Blocker:** `subsystem_get_with_fwname("ipa_fws")` from adsp_load_fw/init
**panics** this recovery kernel. Need another IPA powerup path or modem ELF.
