# CELLULAR 历史记录（原 `CELLULAR_HANDOFF.md`，正文逐字保留）

> **这是什么**：本工程蜂窝适配的**按时间顺序**运行记录（§6.1–§6.60，2257 行），记录了几十次尝试、
> 被推翻的结论与死胡同。它**不是**交付规格，也不可作为操作依据。
>
> **以谁为准**：安装、操作、验收、现场恢复一律看 **`docs/CELLULAR.md`**（权威规格）。
> 本文件与 `CELLULAR.md` 冲突处，以 `CELLULAR.md` 与**源码**为准；`CELLULAR.md` §1.4 已逐条列出
> "日志 vs 代码"的裁定结果。
>
> **已撤回的结论（本文件内仍保留原文，读时务必对照 §6.60）**：
> - `true_service` 不是 PS 附着字段（`NAS 0x24` TLV 0x01 的 byte1 是 **CS Attach**，byte2 才是 PS Attach）；
> - QMI 回包**没有** inter-TLV pad（TLV 是 `type(1)+len(2, LE)+value`）；
> - "无 APN 拨号"或"MCFG autoselect 写入"能修好拨号（两者均已被证伪）；
> - `rmnet_ipa0.tx_dropped >= tx_packets` 能证明数据面已死（不成立：在**可用**的数据面上同样成立）。
>
> 另注：本记录中 `E:\MiMoProject\…`、`F:\DevCache\skyward_new\…` 等路径是源机器的盘符，
> 本机对应路径见 `MEMORY.md` 的路径映射一节；文中的临时脚本（`qmi_seq`/`qmi_replay`/`aio_cell.sh` 等）
> 是实验工具，**不属于交付面**，交付只依赖 `aera-cellular-provider` 与 Skyward 本体。
>
> **目录**（行号按本文件最终行号；正文从第 104 行开始）

- 第 116 行 · ## 1. Where we stand
- 第 133 行 · ## 2. What was proven this session
- 第 135 行 · ### 2.1 `UIM 0x38` — the earlier blocker, solved
- 第 167 行 · ### 2.2 PDC — carrier config is selected *and* activated
- 第 190 行 · ### 2.3 Subscription bind is **per client connection**
- 第 207 行 · ### 2.4 DMS operating mode
- 第 218 行 · ## 3. Reproducible bring-up
- 第 264 行 · ## 4. The remaining blocker
- 第 276 行 · ### 4.1 The firmware crash (important, do not re-derive)
- 第 305 行 · ### 4.2 Candidate next steps, in order
- 第 324 行 · ### 4.3 Known dead ends (do not repeat)
- 第 339 行 · ## 5. Gotchas on this platform
- 第 352 行 · ## 6. Golden sequence from a healthy Android boot (NEW 2026-12-14, strace)
- 第 361 行 · ### 6.1 The arm burst (sent immediately after DMS ONLINE, all SUCCESS)
- 第 384 行 · ### 6.2 Exact DMS 0x2E payload (crash suspect)
- 第 394 行 · ### 6.3 Other never-tried messages (later stages, for completeness)
- 第 403 行 · ### 6.4 Revised experiment order (safer than §4.2)
- 第 413 行 · ### 6.5 Corrections to earlier readings
- 第 422 行 · ### 6.6 Experiment results (recovery, 2026-12-14, scripts `/data/local/tmp/cell_p1.sh` / `cell_p2.sh`)
- 第 451 行 · ### 6.7 Round-2 experiment results (2026-12-14, continued)
- 第 507 行 · ### 6.8 Round-3: qcril boot capture + five refuted hypotheses (2026-12-14)
- 第 560 行 · ### 6.9 Round-4 — QRTR table + full ordered replay (2026-12-14)
- 第 635 行 · ### 6.10 Round-4b — microdump, system window replay, PDC 0x23 still blocked (2026-12-14)
- 第 684 行 · ### 6.11 Round-5 — user checklist executed (USIM switch + LTE force) (2026-12-14)
- 第 712 行 · ### 6.12 Round-5b — PLMN 460/11 set, fast-dial race, still SEARCHING (2026-12-14)
- 第 735 行 · ### 6.13 Round-5c — state=2 is stable; 0x4d TLV0x19=1 is not WDS-ready (2026-12-14)
- 第 751 行 · ### 6.14 Round-5d — correct NAS msgids, long CDMA wait, WDA format still blocked (2026-12-14)
- 第 773 行 · ### 6.15 Round-5e — WDA SetDataFormat found on svc 0x2b; order matters (2026-12-14)
- 第 799 行 · ### 6.16 Round-5f — dial 0x46 is "not registered"; profiles exist; 0xa2 always 0x03 (2026-12-14)
- 第 823 行 · ### 6.17 Round-5g — NAS 0x31 is network scan; system shows registered cells (2026-12-14)
- 第 835 行 · ### 6.18 Round-5h — mode 1→0 is safe; arm + 0x27=01; still state=2 (2026-12-14)
- 第 877 行 · ### 6.19 Round-5i — dial can return SUCCESS; tool loss / modem stuck (2026-12-14)
- 第 916 行 · ### 6.20 Round-5j — state=1 REGISTERED achieved; dial still 0x46 (2026-12-15)
- 第 1595 行 · ## §6.20x — Decisive: the UIM 0x002A failure was a truncation artifact; a clean UIM path does NOT fix 0x00a2 (CLOSES the QMI-replay approach)
- 第 1624 行 · ## §6.21 — AERA-Recovery has a COMPLETE dial suite; ported analysis reveals two non-QMI gaps still untested (2026-12-17)
- 第 1658 行 · ## §6.22 — AERA dial PORTED into cellular.rs; corrected reading: the blocker is the MODEM BOOT, not the QMI dial (2026-12-17)
- 第 1676 行 · ## §6.23 — ROOT CAUSE: the modem/IPA boot ("reprobe") is a TODO stub; ipa_fws is never loaded (2026-12-17)
- 第 1701 行 · ## §6.24 — Probe + attempt run: the unbind/bind reprobe is DISPROVEN; the IPA trigger is `/dev/ipa` (§6.20g), and this boot's modem came up on the kernel PIL path (2026-12-17)
- 第 1733 行 · ## §6.25 — Decisive: kernel-PIL modem carries ds=4 and IPA powers up cleanly, but dial is still 0x46 — the wall is PS data attach, not IPA (2026-12-17)
- 第 1760 行 · ## §6.26 — The `/dev/ipa` fix is functional but the early boot firmware load fails: `firmware_class.path` is NOT honored by the PIL subsystems (2026-12-17)
- 第 1778 行 · ## §6.27 — ★ IPA FIX SUCCESS: subsys0=ipa_fws ONLINE + rmnet_ipa0; the blocker was a modem-partition bind-mount hiding the vendor's firmware dir (2026-12-17)
- 第 1800 行 · ## §6.28 — Modem cannot boot in recovery (mechanism now sealed); the `/nv/item_files/mcfg` premise is REFUTED on odin (2026-12-17)
- 第 1822 行 · ## §6.29 — ★ DECISIVE: the CT datapath is PROVEN LIVE on system; recovery cellular is blocked ONLY by modem boot (2026-12-17)
- 第 1846 行 · ## §6.30 — ★ Modem BOOTS in recovery (firmware placement works, same as IPA) but is torn down ~34ms later by a host-side restart (2026-12-17)
- 第 1879 行 · ## §6.31 — ★ Root cause CONFIRMED: modem is booted then immediately PUT (refcnt→0 → host teardown); the DTB `qcom,boot-enabled` is absent on the mss node and lives in vendor_boot.img (2026-12-17)
- 第 1903 行 · ## §6.32 — ★ BREAKTHROUGH: opening `/dev/subsys_modem` holds the reference and the modem stays ONLINE (2026-12-17)
- 第 1923 行 · ## §6.33 — Auto-dial test: QMI services NEVER register (retry discovery over 20s); NO panic this run; system RIL still dials fine (2026-12-17)
- 第 1942 行 · ## §6.34 — Run 3 (`general-34`): rmt_storage fix WORKS — QMI registers in 1.4s, but new blocker = SIM Absent (2026-12-17)
- 第 1957 行 · ## §6.35 — Run 4 (`general-35`): provision() fixes SIM (Absent→Ready) but the dial wall is unchanged — 0x00a2 err 0x03, dial 0x46; PS data bearer is the wall (2026-12-17)
- 第 1973 行 · ## §6.36 — Run 5 (`general-36`): ds=4 + Dial B + ipa_link(rmnet_ipa3) make NO difference — 0x00a2 err 0x03 and dial 0x46 unchanged (2026-12-17)
- 第 1993 行 · ## §6.37 — Run 6 (`general-37`): MCFG-at-boot test CLOSED — write `mcfg_autoselect_by_uim` to modem EFS + reboot changes nothing; 0x00a2 err 0x03 and dial 0x46 unchanged (2026-12-17)
- 第 2007 行 · ## §6.38 — eSIM hypothesis CLOSED (`general-40`): MIX 4 built-in CT IoT anti-theft eSIM is NOT a second subscription (2026-12-18)
- 第 2016 行 · ## §6.39 — AERA modem-boot enablement + Xiaomi variant (`general-38`/`general-39`): AERA is 100% userspace; no boot/kernel/DTB-level modem enablement anywhere (2026-12-18)
- 第 2025 行 · ## §6.40 — System-side remoteproc + rmnet_ipa count (`general-41`): `/sys/class/remoteproc` EMPTY in system AND recovery; only ONE `rmnet_ipa0` (2026-12-18)
- 第 2033 行 · ## §6.41 — 8-minute NR camp poll (`general-42`): 16/16 SEARCHING, NO transition — delayed-redial hypothesis CLOSED (2026-12-18)
- 第 2040 行 · ## §6.42 — DMS service-set gap (`general-43`): `DMS 0x17`/`0x19`/`0x37` ALL → `QMI_ERR_GENERAL(0x01)` in recovery; only `0x2d` + `NAS 0x24` succeed (2026-12-18)
- 第 2050 行 · ## §6.43 — NAS 0x33 LTE SET + system-side DMS A/B comparison (`general-44`, T23): DMS gap is a **FALSE ALARM** — error was misread; real code 0x39 UNSUPPORTED; PS attach (true_service=2) is the wall (2026-12-18)
- 第 2070 行 · ## §6.44 — AERA peridot = the no-RIL QMI dial reference (`general-45`, google): UIM 0x38 (USIM provisioning) + DPM/WDA data path are the likely missing pieces (2026-12-18)
- 第 2083 行 · ## §6.45 — Linux-kernel-level finding (`general-47`, google.com): `rmnet_data*` is a USERSAPCE rtnetlink device, NOT kernel-created — recovery has no netmgrd/qcrild to create it; recovery kernel may also lack the rmnet link kind (2026-12-18)
- 第 2098 行 · ## §6.46 — UIM 0x38 USIM provisioning test (`general-46`, T26, red line UNLOCKED): provisioning succeeds but PS still does NOT attach; kernel rmnet link kind IS available — two hypotheses disproven (2026-12-18)
- 第 2112 行 · ## §6.47 — Final system-RIL active-message test (`general-48`, T29): NAS 0x44 PLMN form ACCEPTED but PS still never attaches; DMS 0x10 and WDS 0x80/0x8a unusable — the last in-scope QMI SET levers are exhausted (2026-12-18)
- 第 2125 行 · ## §6.48 — PDC carrier-config segment replay (`general-50`, T31): all 117 PDC replies error — carrier-config activation is ALSO blocked in recovery (2026-12-18)
- 第 2138 行 · ## §6.49 — AERA mobile-data partition/feasibility research (`general-51`, T32): user's "must touch other partitions" refined — provider goes in the RECOVERY image (boot_b for odin); the real constraint is kernel↔vendor-module ABI + a dedicated odin mobile_data port (2026-12-18)
- 第 2149 行 · ## §6.50 — PDC config-table diagnostic (`general-52`, T33): table is NON-empty but the factory-default config is active (not the CT MBN); PDC SETs are unusable in recovery — branch verdict = do NOT invest in the Magisk ramdisk, go to the PS-attach prelude (2026-12-18)
- 第 2165 行 · ## §6.51 — PS-attach prelude replay (`general-54`, T35): every QMI-reachable PS-attach lever is now accepted-but-ineffective — synthesized root cause = modem runs the factory-default CDMA-preferred carrier config, and PDC activation (to load the CT MBN) is broken in recovery (2026-12-18)
- 第 2177 行 · ## §6.52 — Option A is dead (`general-55`, T36), and the target RAT is actually 5G NR_SA — our "attached" criterion has been reading the wrong field (2026-12-18)
- 第 2191 行 · ## §6.53 — NAS 0x33 with the system's real RAT mask: accepted, still no registration; mcfg/EFS carrier autoselect is present but inert (`general-56`, T37); consolidated wall (2026-12-18)
- 第 2218 行 · ## §6.54 — AERA odin port: phase-0 plan delivered, and its honest verdict = the port fixes the dial state machine but does NOT break the carrier wall (2026-12-18)
- 第 2230 行 · ## §6.55 — MCFG carrier-load trigger probe: the service is opaque (0xffe4 = Qualcomm-proprietary, no open-source table) — the carrier wall is now confirmed on EVERY reachable QMI path (`general-58`, T39) (2026-12-18)
- 第 2240 行 · ## §6.56 — Path (C) executed: the odin `aera-cellular-provider` is BUILT — verified fully-static aarch64 ELF, no carrier-wall fix (`general-59`, T1.1 done) (2026-12-18)
- 第 2266 行 · ## §6.57 — Path (C) step 2: the AERA provider is PACKED into `boot_b` — `out\skyward-odin-aera.img`, verified, repo untouched (2026-12-18)
- 第 2289 行 · ## §6.58 — Project documentation consolidated + source synced to GitHub fork (2026-12-18)
- 第 2299 行 · ## 6.59 — Two-version AI prompt completed + working area cleaned + handover packaged (2026-12-18)
- 第 2310 行 · ## §6.60 — Six code-side gaps closed, five field names corrected against the IDL, image repacked (2026-12-18)
- 第 2314 行 · ### A. Authoritative IDL check — five field names in this log were wrong
- 第 2333 行 · ### B. The six changes
- 第 2350 行 · ### C. Build, pack, verify
- 第 2356 行 · ### D. Found, deliberately not changed

---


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


**6.20g — IPA powerup SOLVED: `write /dev/ipa 1`; modem REGISTERED; dial still 0x46 (2026-12-15)**

**★ IPA powerup root cause found (was the whole wall):**
- `/vendor/etc/init/ipa_fws.rc` is exactly:
  ```
  on early-boot
  write /dev/ipa 1
  ```
- **`printf '1' > /dev/ipa`** = the trigger. ipa driver write handler calls
  `subsystem_get("ipa_fws")` → subsys-pil-tz pil_boot → IPA ONLINE.
- System dmesg order: ipa_fws powerup @11.69s **BEFORE** modem @13.86s (IPA first).
- All adsp_loader-based start_ipa variants were the WRONG direction (no IPA strings in adsp_loader).

**Verified in recovery (odin, slot_b):**
```
printf '1' > /dev/ipa
[195.618805] ipa_fws: Brought out of reset
[195.618822] subsys_powerup(): pil_boot is successful from ipa_fws
[195.623135] IPA FW loaded successfully
[195.632235] rmnet_ipa completed initialization
[195.632554] IPA driver initialization was successful.
```
- subsys0 state: OFFLINING → **ONLINE**
- `/sys/class/net`: **rmnet_ipa0** appears
- recovery env OK: /vendor mounted (erofs), /vendor/firmware/ipa_fws.* present,
  ueventd firmware_directories includes /vendor/firmware (sysfs-fallback loads it)
- no `ip` binary in recovery (use /sys/class/net)

**Modem bring-up with IPA online: `boot_modem.sh` → modem ONLINE @3s, IPA stays ONLINE,
QRTR servers up (NAS 57 / WDS 61 / DMS 72 / UIM 60).**

**Registration milestone (state 2 → 1):**
- `NAS 0x33 1102001000` (LTE) accepted but NOT applied while ONLINE.
- Apply via **DMS mode1→mode0 cycle**: `0x2e:010100011005000000000000` (offline) →
  `0x2e:010100001005000000000000` (online). Both SUCCESS.
- Result: `recovery cellular --regstate` → **REGISTERED CDMA_1X_EVDO** (was SEARCHING).
  (Note: landed on 1x CS, not LTE.)

**ARM burst now works (no crash, IPA online):**
- `qmi_seq 0 57 "0x02:12010001" "0x70:0108000700000100000000"
  "0x03:100100011301...4d010000" "0x75:01010001" "0xcc" "0x4d"` → **ALL SUCCESS**,
  **0x4d TLV 0x27 len=4 = 01 00 00 00 (SUBSCRIPTION_READY)**, TLV 0x19 shows MCC/MNC 460 11 (CT).
- Previously (6.20f) arm crashed to system without IPA. **IPA online = arm no longer panics.**

**Remaining blocker — dial `WDS 0x20` returns QMI_ERR_0x46 (NO_DATA_SERVICE):**
- `recovery cellular --apn ctnet` → 0x46 (same).
- Raw `WDS 0xaf` (SUCCESS) + `0x20` (system-form payload) → 0x46.
- `WDS 0xa2` always err 0x03 (known recovery behavior).
- No `rmnet_data*` (only rmnet_ipa0).
- **Root cause hypothesis:** modem is on **CDMA_1X_EVDO (CS-only)**, no PS data service.
  Needs **LTE**; LTE attach requires PDC profile (PDC 0x23/0x28 SetSelected fails in recovery).
- 6.20f's n=303 "SUCCESS" was in SEARCHING state (call accepted but not connected);
  REGISTERED-on-1x correctly returns 0x46.

**Best recovery state ever achieved:**
```
modem=ONLINE ipa=ONLINE net=rmnet_ipa0  regstate=REGISTERED CDMA_1X_EVDO
ARM burst all SUCCESS, 0x4d 0x27=01 (SUBSCRIPTION_READY), on 460 11
dial → 0x46 (no PS data; on 1x not LTE)
```

**Next:** get modem onto LTE (fix PDC profile select, or set LTE band config),
then dial should create rmnet_data* + IP. Or dial on 1x/EVDO data bearer if supported.

**Recipe (recovery, verified):**
```
fastboot --set-active=b && fastboot reboot recovery
recovery data                       # mount /data
printf '1' > /dev/ipa               # ★ IPA powerup (THE fix)
sh /data/local/tmp/boot_modem.sh    # modem ONLINE (3s)
# NAS 0x33 LTE + DMS mode1→0  → REGISTERED
qmi_seq 0 <NAS> "0x02:..." ... 0x4d   # ARM burst, 0x27=01
# dial still 0x46 until LTE/PDC solved
```

**6.20h — persist was NEVER mounted; 0x46=70 is PDP_SESSION_RESTART_TIMEOUT (2026-12-15)**

**★ persist partition was never mounted in recovery (root cause candidate):**
- `boot_modem.sh` does `mount --bind /skyward/persist /mnt/vendor/persist || true`,
  but `/mnt/vendor/persist` did NOT exist → bind silently failed (error swallowed).
- `/skyward/persist` was an EMPTY directory. **This is why modem ran on default NV.
  persist holds the carrier/modem config (NV, rfs, mcfg, LTE/1x band data).**
- Fix: `mkdir -p /mnt/vendor/persist` + `mount -t ext4 -o ro /dev/block/sda21 /skyward/persist`
  + `mount --bind /skyward/persist /mnt/vendor/persist`. Verified: full persist tree
  (secnvm, rfs/{mdm,mpss,apq,msm,slpi,tn,wpss}, iar_db, misys, qxwz, uwb, vpp…).
- `rfs/mdm/*` are empty runtime dirs (normal; modem repopulates).
- modem boot with persist mounted: 3s ONLINE, IPA 3s ONLINE, rmnet_ipa0, QRTR up.

**★ 0x46 decodes to QMI_WDS_ERR_PDP_SESSION_RESTART_TIMEOUT (0x46 = 70 dec), NOT
NO_DATA_SERVICE.** (QMI_WDS_ERR_NO_DATA_SERVICE = 0x11, NO_1X = 0x1a, NO_EVDO = 0x17.)

**★ SYSTEM IS ALSO ON CDMA_1X_EVDO — "need LTE" hypothesis is WRONG:**
- System-side golden (slot_a) NAS 0x24 TLV 0x01 = `01 02 01 02 01 08`:
  state=0x01 (REGISTERED), rat=0x02 (CDMA_1X_EVDO). Same as recovery.
- Recovery: state=1 REGISTERED, rat=0x02 CDMA_1X_EVDO.
- **System dials successfully ON 1x/EVDO** (rmnet_data2 = 10.81.61.38/30).
  So 1x/EVDO data bearer IS available; recovery dial fails for another reason.

**WDA SetDataFormat is the missing pre-step (system RIL does it before dial):**
- WDA service = `svc=0x2b inst=4610` port=1 (NOT UIM which is 0x0b port=60).
- `qmi_seq 0 1 "0x20:10010000110100011201000013010000"` → **SUCCESS**.
- After WDA SetDataFormat, WDS 0x20 (APN payload, from cellular.rs dial())
  changed from immediate 0x46 → **EAGAIN (no reply)** — behavior moved, but then
  modem's QMI services hung (NAS 0x33 also EAGAIN). Recovery = reboot modem.
- CDMA-style WDS 0x20 (IP family only, `0x20:19020000`, NO APN — CDMA uses default
  profile, APN is GSM-style) → still 0x46, but modem does NOT hang (replies).

**Decision:** must capture the system RIL's REAL WDS 0x20 payload. /data/local/tmp is
the same dir on the system side (same /data), so switch to slot_a system and use
qmi_ind/qmi_seq to capture RIL's dial (or toggle airplane mode and capture).

**Recipe state (recovery, persist mounted, verified):**
```
mount -t ext4 -o ro /dev/block/sda21 /skyward/persist
mkdir -p /mnt/vendor/persist && mount --bind /skyward/persist /mnt/vendor/persist
printf '1' > /dev/ipa
sh /data/local/tmp/boot_modem.sh     # modem ONLINE 3s, DMS port drifts (67/71)
qmi_seq 0 57 "0x33:1102001000"       # LTE pref SUCCESS
qmi_seq 0 <DMS> "0x2e:010100011005000000000000"  # mode1
qmi_seq 0 <DMS> "0x2e:010100001005000000000000"  # mode0 → REGISTERED CDMA_1X_EVDO
qmi_seq 0 1 "0x20:10010000110100011201000013010000"  # WDA SetDataFormat SUCCESS
qmi_seq 0 61 "0x20:19020000"         # CDMA-style dial → still 0x46 (replies)
```
Ports this boot: DMS 71 / NAS 57 / WDS 61 / UIM 60 / WDA 1 (drift, re-lookup).
```

**6.20i — System side (slot_a) comparison: WDS profile EXISTS there (2026-12-15)**

System booted on slot_a: root (magisk), boot_completed=1, rmnet_data2 = 100.157.240.76/29
(**system dial SUCCEEDS** this boot). System-side ports: NAS 74 / DMS 90 / WDS 78 /
UIM 77 / PDC 34 / WDA 1.

| probe | system (slot_a) | recovery (slot_b) |
| --- | --- | --- |
| NAS 0x24 TLV 0x01 | `01 02 …` = REGISTERED CDMA_1X_EVDO | REGISTERED CDMA_1X_EVDO |
| PDC 0x20 GetProfileList | SUCCESS, **no profile TLV** (empty) | same (empty) |
| WDS 0x27 GetProfileList | SUCCESS + **TLV 0x01 len=2 `00 05`** | **not yet checked** |
| WDS 0x25 | 0x0f | — |
| WDS 0x22 GetProfileInfo (id=0,type=0) | SUCCESS + TLV 0x01 len=1 `01` | — |
| DMS 0x0c/0x0e GetDataProfile | 0x39 | — |

**System has a WDS profile; recovery must be checked for the same.** The earlier
"system-form" WDS 0x20 payload used in recovery already carries the CT CDMA credentials
(TLV 0x17 auth = `ctnet@mycdma.cn`, TLV 0x18 username = `vnet.mobi`, TLV 0x19 IP family,
0x35/0x39/0x3d, 0x3e) — but that attempt had **no WDA SetDataFormat first and no persist
mounted**. Next: recovery, persist mounted + WDA SetDataFormat SUCCESS + WDS 0x20 with the
full system-form payload. Also test WDS 0x26 SetProfile before dial.

**6.20j — WDS profile TYPE mismatch: system CDMA(05) vs recovery 3GPP/LTE(06); SetProfile always hangs modem (2026-12-15)**

**★ WDS GetProfileList TYPE difference — the real root cause signal:**
- system (slot_a): WDS 0x27 TLV 0x01 len=2 = `00 05` → profile 0, **type 5 (CDMA/HR)**
- recovery (slot_b): WDS 0x27 TLV 0x01 len=2 = `00 06` → profile 0, **type 6 (IP_3GPP = LTE)**
- **recovery's WDS profile is LTE/3GPP typed, but the modem is REGISTERED on
  CDMA_1X_EVDO → the data call can never match. System uses CDMA(5) → matches.**
- Both reply SUCCESS; the profile TYPE is what differs. QMI_WDS_PROFILE_TYPE:
  IP_PDP=0, IP_NON_PDP=1, IP_PDP_CDMA=2, IP_NON_PDP_CDMA=3, IP_PDP_CDMA_HR=4,
  IP_NON_PDP_CDMA_HR=5, IP_3GPP=6.

**★ WDS SetProfile (0x26) ALWAYS hangs the modem's QMI in recovery — 3 times, any payload**
- `0x26:0101000002010005180900…` (full) → hang
- `0x26:010100000201000519020000` (minimal) → hang
- Symptom: request sent, no reply, then ALL QMI services (NAS/DMS/WDS) return EAGAIN
  forever; modem stays ONLINE but QMI is dead. Recovery = reboot modem.
- **A hang (not refusal) on a profile write means recovery's modem is missing the
  carrier/modem config (mcfg / MCFG) load.** System RIL loads MCFG at boot; boot_modem.sh
  does not. This is the deeper root cause candidate for the whole 0x46 wall.

**mcfg NOT found in persist or /vendor:**
- `/skyward/persist` (now mounted) has NO `mcfg*`; only secnvm, rfs/{mdm,mpss,apq,msm,
  slpi,tn,wpss}, iar_db, misys, qxwz, uwb, vpp.
- `/vendor/etc/modem/` = only Diag.cfg / modem_custom_diag.cfg / modem_diag_data_*.cfg.
- `/vendor/firmware_mnt/image/` = modem.b00-b09 + Data.msc + adspr.jsn… (fw blobs, no mcfg).

**WDS 0x20 with profile_id=0 (0x11 TLV) also → 0x46** (still uses type-6 profile).

**★ boot mode trap:** `fastboot reboot` boots the **system** (Skyward's boot image
chains to system in normal mode); you need **`fastboot reboot recovery`** to reach the
Skyward UI. In this session `fastboot --set-active=b + reboot` landed in the system
(boot_completed=1, shell uid=2000, rmnet_data0-5 present) — NOT recovery. From the system,
`adb reboot recovery` enters Skyward recovery. Slot_b system has NO Magisk root.

**Next:** (1) capture the system RIL's real WDS 0x20 payload (strace qcril / toggle
airplane + qrtr capture) to confirm the exact profile and TLVs it uses; (2) find where
MCFG loads from on this device so recovery's modem can load it too; (3) once modem has
the carrier config, SetProfile should not hang and dial should proceed.

**6.20k — ★CAPTURED the system RIL's real WDS dial sequence via strace qcril (2026-12-15)**

Method: system side (slot_a, root). `strace -f -p <qcrilNrd pid> -e trace=sendto,sendmsg
-s 600 -o qcril_trace.txt`, then `cmd connectivity airplane-mode enable/disable` to force
re-dial. qcrilNrd = 2 procs (2222/2237, 92 threads). strace attach OK (92 threads).
Trace: 387 lines, 353 sendto. Parsed by Python (parse_qmi.py / parse_qmi2.py).

**★ THE DIAL SEQUENCE (system RIL, before each WDS 0x20):**
```
txn=1  0xa2  len=15 100800040000000100000011010004   # SetDataService?
txn=2  0xaf  len=7  01040001000000                    # SetAutoconnect (TLV 0x01 u32=1)
txn=3  0x4d  len=4  01010004  (or 01010006)           # (TLV 0x01 = IP family 4/6)
txn=4  0x20  len=61 16010003170f0063746e6574406d7963646d612e636e
                    180900766e65742e6d6f6269 19010004 35010001 39010001
                    3d010001 3e08003100000000000000  # StartNetworkInterface
```
- fd=121/130: full 0xa2→0xaf→0x4d→0x20. fd=115/127: only 0x4d→0x20 (0x19=04).
- **0x20 payload is EXACTLY the "system-form" payload tried in recovery before**
  (TLV 0x16=03/00, 0x17 auth=`ctnet@mycdma.cn`, 0x18 user=`vnet.mobi`, 0x19 IP family
  0x04/0x06, 0x35/0x39/0x3d=1, 0x3e=31 00 00 00 00 00 00 00).
- **So the 0x20 payload is NOT the difference — the 3 pre-dial messages are**
  (0xa2 SetDataService + 0xaf SetAutoconnect + 0x4d). Recovery only sent 0x20.

Other captured messages: fd=106 0x27 (GetProfileList, custom TLVs 0x8f/0x9a/0x9b/0x9c/
0xa1/0xa2/0xad/0xae/0xdd — qcril's own profile structure), fd=96 0xa2/0xaf/0x4d/0x22,
fd=78 0x73/0x74/0x2d/0x2e, fd=40 0x43/0x44/0x6c/0x4d/0xac/0x31/0x03/0x02/0x70/0xcc.

**Next:** recovery, reproduce the full sequence: WDA SetDataFormat + 0xa2 + 0xaf + 0x4d
+ 0x20 (system payload) and check for rmnet_data* + IP. This is the highest-probability
path to a successful dial.

**6.20l — 0xa2 SetDataService CONFIRMED to kill the whole modem QMI stack (clean repro on fresh modem); data service 4 missing is the wall (2026-12-15)**

**Recovered the hung modem (was QMI all-EAGAIN from prior 0xa2):**
- `rmmod start_modem + insmod + echo 1 > boot_adsp/boot` did NOT restart the modem —
  dmesg showed no new "modem subsystem is up" (boot trigger unreliable when up).
- `echo 1 > /sys/kernel/boot_adsp/ssr` → **full device reboot** → landed in the
  **SYSTEM (slot_b, no root, "adbd cannot run as root in production builds")** — the
  boot-mode trap. `adb reboot recovery` returns to Skyward (adbd root, debuggable=1).
- Fresh recovery boot needs `recovery data` first (/data unmounted → tools gone).
  Then: persist mount (sda21 ro → /skyward/persist + bind to /mnt/vendor/persist),
  `printf '1' > /dev/ipa`, `sh boot_modem.sh` → modem ONLINE 3s, IPA ONLINE, rmnet_ipa0.
  **Ports drifted after restart:** WDS 62→61, DMS 73→71, NAS 57, UIM 60, WDA 1.

**QMI recovered → then reproduced the 0xa2 hang CLEANLY:**
- WDS 0x27 GetProfileList → **real reply, TLV 0x01 = 00 07 (7 profiles)** (QMI healthy).
- NAS 0x33 `1102001000` + DMS mode1→0 → REGISTERED CDMA_1X_EVDO (0x24 TLV 0x01 =
  `01 02 01 02 01 08`).
- WDA 0x20 SetDataFormat `10010000110100011201000013010000` → SUCCESS.
- **WDS 0xa2 SetDataService `100800040000000100000011010004` → EAGAIN, then PDC (svc 0x5,
  port 67) 0x21/0x22 ALSO EAGAIN. Modem stays ONLINE but the ENTIRE QMI stack is dead.**
- → The 0xa2 hang is NOT a stale state; it is the modem's real response to a
  SetDataService for a data service it does not have. **Data service 4 does not exist in
  recovery's modem** — confirming MCFG/carrier-config is the deep root cause.

**Trace re-analysis (parse_qmi3.py) — the system RIL's data-service setup before dial:**
- fd=106 (WDS) sends carrier-profile discovery **0x29/0x2a/0x2b/0x27** with profile TLVs
  **0x8f/0x9a/0x9b/0x9c/0xa1/0xa2/0xad/0xae/0xdd** (0x9b auth=`ctnet@mycdma.cn`,
  0x9c user=`vnet.mobi`, 0xdd=`31 00 00 00 00 00 00 00`) — qcril's own profile structure.
- fd=115/121/130/127 dial with **0x21 (`010400e09eda6d` / `01040010d4da6d`, txn=8, BEFORE
  0xa2) → 0xa2(dsid 04) → 0xaf → 0x4d → 0x20 → 0x2d (`10040010820000`) → 0x2d (`10040000080000`)**.
- fd=96 dials with **dsid 03/02** (0xa2 `...11010003`/`...11010002`).
- fd=124/133 (port=79, other QMI service) send **0x2b = SetDataService payload
  (`100800040000000100000011010004`) + 0x2d = SetAutoconnect payload (`01040001000000`)**.

**qcrilNr.db pulled (system side) and inspected:**
- `qcril_cdma_operator_specific_config`: **FORCE_ON_DC=1** for 460/03, 460/11, 454/03,
  454/31, 204/04 (China Telecom CDMA etc.).
- `qcril_manual_prov_table`: 6 ICCIDs (USER_PREF=1).
- `qcril_properties_table`: 172 rows, no APN/data-service profile entries.

**Decision point:** recovery modem lacks data service 4; the system RIL creates/configures
it at boot (PDC/MCFG/WDS-profile), recovery never does. 0xa2 + PDC both die.
**Path A** (decisive): system slot_a, strace qcril from early boot / on RIL re-init to
capture the PDC/MCFG/data-service-creation messages, replay in recovery.
**Path B** (cheaper, speculative): recovery, before 0xa2 replay the system's WDS setup
messages (0x21 + fd=106 discovery 0x27/0x29/0x2a/0x2b) — but these are mostly reads, low odds.

**6.20m — ★FOUND the MCFG config mechanism: RIL sets `/nv/item_files/mcfg/mcfg_autoselect_by_uim`
on vendor service svc=0xffe4 msg 0x0002 (2026-12-15)**

Path A done: system slot_a (Magisk su), killed qcrilNrd and strace-attached the restarted
instance (pids 17903/17907), captured RIL re-init. 2328 sendto lines parsed (parse_ril.py).

**★ THE MCFG CONFIG MESSAGE (the missing carrier-config setup):**
- Service: **svc=0xffe4** (vendor custom; recovery also exposes it, port 17 first boot).
- Message: **0x0002**, payload 529 B, sent 27x at RIL init (txn=1..38) + again at data setup.
- Payload contains the EFS path **`/nv/item_files/mcfg/mcfg_autoselect_by_uim`**
  (len-prefixed 0x2b bytes) + zeros — tells the modem to select the MCFG by UIM.
- Other 0x0002 msgs in the batch set NV items: hdyra_listener_mask_diag_log, etc.
- **This is how the system's modem gets the CDMA carrier config (MCFG) → data service 4.
  boot_modem.sh never sends it → recovery modem uses default MCFG → type-6/LTE profile →
  no data service 4 → 0xa2 hangs, dial 0x46.**
- Message bytes saved: `F:/DevCache/skyward_new/skyward/docs/mcfg_payload.txt` (the mcfg one)
  and `spec_ffe4_mcfg.txt` (all 27 unique 0x0002 config msgs).
- The RIL does NOT upload the MCFG data itself (no big blob in trace) — the modem reads
  mcfg_sw.mbn from its own EFS/firmware; the RIL only sets the selection policy.

**System port map this boot (re-run qrtr_lookup):** WDS svc 0x1 = 78, DMS svc 0x2 = 89,
NAS svc 0x3 = 74, UIM svc 0xb = 77, PDC svc 0x5 = 84, **MCFG svc 0xffe4 = 18**.

**Next:** recovery, send the svc 0xffe4 config batch (mcfg_autoselect_by_uim) to the modem,
then restart the modem so it re-selects MCFG by UIM (CT CDMA) → data service 4 should appear →
WDS 0x27 should report type-5 profile → 0xa2/dial should succeed. Test: WDS 0x27 type,
then WDA 0x20 + 0xa2 + 0xaf + 0x4d + 0x20.

**6.20n — DIAL no longer hangs (breakthrough) but the call is network-rejected; MCFG batch not sent this boot (2026-12-16)**

WDS 0x20 DIAL with the system's exact bytes (fd 118 L1591: TLV 0x16 auth=3 / 0x17 ctnet@mycdma.cn /
0x18 vnet.mobi / 0x19 data-service=4 / 0x35+0x39+0x3d / 0x3e ipcfg) now returns immediately with
TLV 0x01 = QMI_RESULT SUCCESS (previously the whole QMI stack hung dead). The WDS config sweep
(0x2a/0x2b/0x28, spec_wds_cfg.txt) converted "hang forever" into a quick reply. No rmnet_data0
appears; /sys/class/net still has only rmnet_ipa0, /proc/net/dev all-zero.

**QMI TLV format discovery: this modem uses 2-byte little-endian TLV lengths (type(1)+len(2LE)+value),
not the standard 1-byte len.** Verified: the 61-byte dial payload = exactly the sum of 8 TLVs, and
the 21-byte reply = 7+7+7. Skyward's qmi layer already writes u16 lengths (cellular.rs), consistent.
(This also explains earlier byte-count mismatches.)

**The data call does NOT come up — evidence chain:**
- Dial reply carries TLV 0x02 = 01 00 46 00 (call-end: type 0x0001, reason 0x0046).
- WDS 0x2d GetCurrentSettings (100400ffffffff) replies with ONLY TLV 0x02 = 01 00 0f 00 — no result,
  no IPv4/IPv6/DNS. No data call exists.
- Post-dial 0x2d (10040010820000 / 10040000080000) "replies" are pure call-end indications (no
  result TLV 0x01) — the modem pushes an indication, not a response.
- 0xa2 SetDataService (ds=4, 100800040000000100000011010004) went from "hang forever" to
  FAILURE result 0x0001 error 0x0003.
- call-end type 0x0001 ≈ MOBILITY_MMGW_FAILURE (network-side MMGW rejects the PDP), reason 0x0046/0x000f.
- Reading: the modem accepts the dial but the NETWORK rejects the PDP context (MMGW/network-side),
  so no rmnet_data0 and no IP.

**MCFG batch (svc 0xffe4) NOT sent this boot — confirmed:**
- boot_modem.sh contains no 0xffe4 MCFG message (only insmod start_modem.ko + boot_adsp/boot).
- Timeline: kernel boot ~04:25 UTC, modem MPSS powerup at kernel t=4392 (~05:38); this boot ran the
  WDS config sweep (spec_wds_cfg.txt 05:01); spec_mcfg_batch.txt is 02:12 = a PREVIOUS boot's file,
  not re-sent this boot (matches "MCFG not re-verified this boot").
- 0xa2 hang→FAILURE 0x0003 fits "modem recognizes the message but data service 4 still does not
  exist (no CT MCFG selected)".

**Device state:** recovery, same boot (one adb re-enumeration only), modem ONLINE, ports WDS=61/
NAS=57/DMS=71 (unchanged), dial no longer hangs, call not established, no rmnet_data0.

**Next (pending user confirmation):** while the modem is up, send the svc 0xffe4 MCFG batch
(spec_mcfg_batch.txt, mcfg_autoselect_by_uim) → adb reboot recovery → re-run the recipe
(recovery data / printf 1 > /dev/ipa / boot_modem.sh) → the modem re-selects MCFG by UIM
(CT CDMA) → data service 4 should appear → re-register (NAS 0x33 + DMS mode 1->0) → re-dial.
Verify: WDS 0x27 profile type, whether 0xa2 returns SUCCESS, rmnet_data* + IP.
**6.20o — MCFG full loop did NOT fix 0x46; root cause confirmed as PS attach never happening (2026-12-16)**

**Executed the MCFG full loop (user-approved):** sent svc 0xffe4 MCFG batch (spec_mcfg_batch.txt, 27 msgs, mcfg_autoselect_by_uim + NV items) → `adb reboot recovery` → re-ran recipe (recovery data / mount persist / `printf 1 > /dev/ipa` / boot_modem.sh) → re-register (DMS mode 1→0 port 69 + NAS 0x33 port 57) → re-dial WDS 0x20 port 61. Result: **dial still FAILURE 0x46**, 0xa2 SetDataService ds=4 still FAILURE 0x0003.

**CRITICAL CORRECTION — the dial never succeeded. TLV 0x02 in this modem's replies = result(2)+error(2) (2-byte LE).**
- Dial reply TLV 0x02 = `01 00 46 00` = result 0x0001 FAILURE, error 0x0046 = QMI_ERR_NO_DATA_SERVICE.
- The 6.20n reading ("TLV 0x01 = QMI_RESULT SUCCESS + TLV 0x02 = call-end type 0x0001 / reason 0x0046 = MMGW_FAILURE") was WRONG: TLV 0x01 = packet data handle = 0 (no handle). The call-end-reason / MMGW narrative is DISPROVEN. Dial has always returned 0x46 (NO_DATA_SERVICE), consistent with turn-4 note.
- DMS mode / NAS 0x33 replies `00 00 00 00` = genuine SUCCESS (2-byte result+error).

**Re-verified this boot (fresh after MCFG reboot, modem+IPA ONLINE, ports MCFG=17/NAS=57/WDS=61/DMS=69):**
- NAS 0x24 serving system: TLV 0x01 = `01 02 01 02 01 08` → byte0 = CS registration = 0x01 (REGISTERED), **byte1 = true_service_status = 0x02 (SEARCHING)** — the PS/packet data service NEVER attaches. byte2 = preferred data path = 0x01. TLV 0x12 PLMN 460 11 (China Telecom).
- **WDS 0x2a GetProfileList: SUCCESS** (TLV 0x02 = `00 00 00 00`), TLV 0x01 lists profile types 0x01–0x0d (id 0x0000 each). → Profiles DO exist; this is NOT a missing-profile problem. (Earlier "0x27 GetProfileList FAILURE 0x0001" was a mislabel: 0x27 = CreateProfile, sent `10020000`; the real 0x2a is SUCCESS.)
- **PDC 0x24 GetSelectedConfiguration (port 68): FAILURE 0x0011** — PDC present but no selected config.
- WDS 0xa2 SetDataService ds=4: FAILURE 0x0003 — data service 4 still not provisioned.
- MCFG batch replies confirmed config paths (mcfg_hw/oem_hw.txt, mcfg_sw/oem_sw.txt); 0x0002 replies = TLV 0x01 `00 00 00 00` SUCCESS; 0x0021 = FAILURE 0x39.

**Reading / root cause:** the MCFG autoselect-by-UIM does NOT create data service 4 in recovery. The recovery modem boot (boot_modem.sh) never provisions the PS packet-data path: CS (voice) registers on 1x, but true_service_status stays SEARCHING → no PS bearer → WDS dial returns NO_DATA_SERVICE (0x46). This is consistent with prior observations: dial "SUCCESS" (n=303, 17B call params, 6.20f) only appeared WITHOUT IPA and was phantom (no rmnet_data0); with IPA up the modem correctly refuses (0x46). 6.20f's "SUCCESS" was the same missing-PS state (call accepted but not connected), not a real data call.

**Rejected/confirmed dead (accumulated):** single 0x28 SetProfile; MCFG autoselect re-select batch; "0x27 should be 00 05" (counter, not profile list); call-end/MMGW narrative (disproven); MCFG batch + reboot (still 0x46); SetProfile 0x26 hangs modem QMI (recovery lacks MCFG load source); WDA while ONLINE stops DMS/NAS answering; unbind subsys-pil-tz breaks modem.

**Next (needs user decision):** the PS-attach blocker is environmental (recovery boot lacks the carrier data provisioning). Remaining levers are speculative: force LTE-only attach + confirm RAT 0x0d (NAS 0x33 didn't switch RAT), UIM dual-AID activation (no captured bytes in system trace), MBN/RF carrier config load (MCFG path proven insufficient). Recommend reassessing whether recovery cellular data is achievable, or pivoting to documenting the limitation + Skyward dial-code correctness (rich TLVs 0x16/0x17/0x18/0x35/0x39/0x3d/0x3e to match system RIL for CT).

**6.20p — B empirically closed: rich CT TLVs do NOT change the 0x46; qmi::result_ok verified correct (2026-12-16)**

**Verified Skyward's result parsing is CORRECT (hypothesis DISPROVEN):**
- `skyward-net/src/qmi.rs` `result_ok` (L363-370) reads the RESULT from **TLV 0x02** (v[0],v[1] LE == 0), the standard QMI convention — NOT TLV 0x01.
- `cellular.rs` `dial()` (L240-242) calls `qmi::result_ok` and returns `refused(...)` on false. There is NO "made no rmnet interface" masking path for a 0x46 reply; the "made no rmnet interface" message (L246-248) is only reached after a genuine SUCCESS with no interface (the no-IPA phantom case, 6.20f).
- Conclusion: Skyward correctly reports the modem's 0x46 NO_DATA_SERVICE refusal. No parsing bug to fix.

**Empirical B test — verbatim system-RIL StartNetworkInterface, still 0x46:**
- Sent the exact system RIL dial TLV set (fd 118 L1591: 0x16 auth=3 / 0x17 ctnet@mycdma.cn / 0x18 vnet.mobi / 0x19=04 / 0x35=01 / 0x39=01 / 0x3d=01 / 0x3e=8B) to WDS 0x20 port 61 via `qmi_seq 0 61`.
- Reply (21 B): TLV 0x02 = `01 00 46 00` (FAILURE NO_DATA_SERVICE), TLV 0x01 = `00 00 00 00` (no handle). **Identical to the minimal-TLV dial.**
- **The rich CT TLVs (auth/username/password/IPv4-only/0x35/0x39/0x3d/0x3e) have NO effect on the outcome.** B = alignment-only; it cannot fix recovery dial. The code-alignment idea is now empirically closed as a fix path.

**Where this leaves the problem:** B (rich TLVs) empirically dead; C (PDC 0x20/0x24 → 0x0011) dead; A is the only remaining lever. The PS-attach blocker is environmental: recovery boot never loads the CT carrier config (default MCFG → type-6 LTE profile; system loads carrier MCFG → type-5 CDMA, §6.20j). MCFG autoselect batch did not create data service 4; WDS 0xa2 ds=4 FAILURE 0x0003. The two remaining realistic paths: (1) fresh system-side capture of the carrier provisioning sequence (boot system, capture modem QMI from start to successful dial, find what provisions data service 4 / CDMA path, replicate in recovery); (2) document the limitation.

**6.20q — ★MAJOR: the system's SUCCESSFUL dial carries NO APN; the "known system dial bytes" is the FAILING variant (2026-12-16)**

Parsed the two dials in the complete system-RIL boot trace `qcril_boot_payloads.txt`:

**Dial A — FAILS (RX `02 04 00 20 00 1a 00 02 04 00 01 00 0e 00 01 04 00 00 00 00 00 10 02 00 01 00 11 04 00 03 00 71 04`, result=1 err=0x0e(14)), L5467/5469:**
```
00 04 00 20 00 3d 00 16 01 00 03 17 0f 00 63 74 6e 65 74 40 6d 79 63 64 6d 61 2e 63 6e
18 09 00 76 6e 65 74 2e 6d 6f 62 69 19 01 00 04 35 01 00 01 39 01 00 01 3d 01 00 01 3e 08 00 31 00 00 00 00 00 00 00
```
This is EXACTLY the payload §6.20p sent to recovery (and the §6 "known system dial bytes") — i.e. **the payload we've been calling "the system dial" is the one the system itself REJECTS** (0x0e = QMI_ERR_INVALID_ARG-like; the modem refuses the APN/auth-bearing dial).

**Dial B — SUCCEEDS (RX `02 04 00 20 00 0e 00 02 04 00 00 00 00 00 01 04 00 00 ae c1 3b`, result=0 err=0x0, packet-data handle `0x00aec13b`), L5629/5631:**
```
00 04 00 20 00 1f 00 16 01 00 00 19 01 00 04 35 01 00 01 39 01 00 01 3d 01 00 01 3e 08 00 02 00 00 00 00 00 00 00
```
**No APN TLV at all. auth (0x16)=0x00, ip_fam (0x19)=0x04 (IPv4), 0x35/0x39/0x3d=01, 0x3e=`02 00 00 00 00 00 00 00`.**

**Root cause reading:** this is a China Telecom **CDMA NON_PDP** profile (§6.20j type-5 IP_NON_PDP_CDMA_HR) — the data path is provisioned from the SIM/carrier config, not from an APN in the dial. The system dials with NO APN; Skyward's `dial()` (cellular.rs L226-236) insists on an APN TLV (0x14) + 0x19=0 dual, so it sends an APN-bearing call the modem refuses (recovery 0x46). The APN TLV is not merely cosmetic — the modem differentiates.

**Experiment in flight (dialB_cell.sh):** after the recovery recipe (aio_cell.sh), replay the trace's exact pre-dial WDS sequence (0x00af / 0x00a2 ds=4 n=2 / 0x004d 06,04 / DMS 0x0074) then Dial B (no APN), and check for rmnet_data* + IP. Outcome appended below when the device run reports.

**Fix direction if Dial B succeeds:** change Skyward `dial()` to send the NON_PDP dial (no APN, auth=0, ip_fam=4, 0x35/0x39/0x3d/0x3e) when the profile is CDMA NON_PDP — or add a `dial_raw`/no-APN path used for `--apn ctnet` on this device.

**6.20r — BLOCKER: recovery 内基带启动现在可复现地内核 panic（boot_reason=kernel_panic,modem），Dial B 未发出 (2026-12-16)**

**Result of the §6.20q dial test:** NOT RUN. The subagent's `dialB_cell.sh` never got to send WDS 0x0020 — the modem boot itself (`aio_cell.sh` → `insmod start_modem.ko` + `boot_adsp/boot=1`) panicked the kernel **twice, reproducibly**.

- **起点 STATE**: `recovery SLOT=_b ROOT=no DATA=1 ADB=recovery`（/data 已预挂载，decrypt-data 非必需）。
- **终点 STATE**: `recovery SLOT=_b ROOT=no DATA=0 ADB=recovery`（子代理已把设备恢复到任务预期工作态）。
- **modem 状态**: 崩溃前始终 `OFFLINING`，从未 ONLINE。端口未及查询。`dialB.log` 两轮均 0 字节（崩溃早于日志落盘）。
- **关键证据**: `getprop ro.boot.bootreason = kernel_panic,modem`（两轮复现一致）。
- **结论**: 这是**新出现的、可复现的**阻塞，不是 §6.20q 拨号载荷的问题。modem 处于 OFFLINING 遗留态（继承自上次 system 里 modem 在线后 reboot 到 recovery）时，手工 insmod + boot=1 会内核 panic；此前会话 aio_cell.sh 在 recovery 是能到 ONLINE + 拿到端口的（§6.20 前段）。需先清 modem 状态（干净重启循环 / 处理遗留 ramdump）再重试。

**附带发现（子代理）：** `device.ps1 push` 不保留 `.sh` 执行位——设备端 `./aio_cell.sh` 需先 `chmod +x`（aio_cell.sh 自身只 chmod 755 二进制，不含 .sh）。

**6.20r-add — warm reboot does NOT clear the OFFLINING wedge; cold boot / PIL reset needed (2026-12-16)**

Follow-up: full warm reboot cycle (`to-system`(_a) → `to-recovery`(_b)) left `subsys8/state` at **OFFLINING, static for 18s+** — NOT reset to OFFLINE. boot_reason clean (`no_boot_reason`), device healthy, no active panic. Subagent correctly REFUSED to re-run `dialB_cell.sh` (its first step `insmod start_modem.ko` + `boot=1` is the exact op that panicked twice).

**Reading:** the modem PIL is wedged at the subsystem-restart level and persists across warm reboots (modem firmware/driver latch, likely held by a pending crash-ramdump or an unfinished SSR from the prior system-session's modem-online → `adb reboot recovery`). Warm reboot cannot reset it. `ramdump_*.sh` are collection-only (enable+read on crash), not reset tools. `echo 1 > /sys/kernel/boot_adsp/ssr` = full reboot (known-bad, §3).

**Required to proceed:** cold boot (power off→on) to reset modem PIL hardware, OR drain the pending ramdump (`/dev/ramdump_modem`) to complete the crash handling, OR a PIL-level reset. Any of these must precede any further `aio_cell.sh` run.

**6.20r-add2 — ramdump path DISPROVEN; it's a SYSTEMIC subsys OFFLINING state, not a wedged modem (2026-12-16)**

Probe (`modem_reset_probe.sh`) results — ramdump is NOT the blocker:
- `/dev/ramdump_modem` and `/dev/ramdump_microdump_modem` both **size=0** (nothing pending); `enable_ramdumps/mini` already 0; `crash_count=0`; `waiting_for_supplier=0`. Drain + disable changed nothing: `subsys8=OFFLINING` static t=3..18s before AND after.
- **KEY: 9 of 10 subsys (0,1,2,3,4,5,7,8,9) are ALL `OFFLINING` simultaneously**; only `subsys6=ONLINE`. This is a **systemic/global** subsystem-restart state, not a single wedged modem.
- `subsys8` sysfs (`soc/4080000.qcom,mss/subsys8`): has `crash_count`(ro) `firmware_name`(rw) `restart_level`(rw,=SYSTEM) `state`(ro) `system_debug`(rw,=reset) `waiting_for_supplier`; **NO** restart/load/unload/state-write trigger.
- dmesg: **no** mss/subsystem_restart/ramdump events at all; `bootreason` empty; only keymaster loop + battery + SELinux permissive denials.
- `restart_level=SYSTEM` explains why the modem boot panic reboots the whole system; `system_debug=reset` is a writable control (untried).

**Reading:** OFFLINING here is likely the subsystem framework's global "not-up/shutdown" state across a recovery boot, not a lock. The ramdump theory is dead. The modem boot panic (`kernel_panic,modem`) is a separate firmware/driver crash, possibly from a bad persisted state left by prior experiments (MCFG/PDC/rich-TLV rounds). Next levers: (a) cold boot to reset modem HW, (b) probe `/sys/kernel/boot_adsp/` controls, (c) system-side real SSR — but unbind is red-lined.

**6.20s — §6.20q DISPROVEN for recovery: Dial B (no-APN) also 0x46; the wall is data service 4, not the dial payload (2026-12-16)**

**Dial B test (modem ONLINE, only QMI sent, no modem reboot):** `dialB_only.sh` sent WDS 0x0020 with the system's successful no-APN payload (`16 01 00 00 19 01 00 04 35 01 00 01 39 01 00 01 3d 01 00 01 3e 08 00 02 00 00 00 00 00 00 00`).
- **0x0020 RX `02010020000e000204000100460001040000000000`**: result TLV `02 04 00 | 01 00 46 00` = FAILURE **0x46**; handle TLV `01 04 00 | 00 00 00 00` = 0. **Identical to Dial A (APN).**
- 0x002d GetCurrentSettings RX `0202002d00070002040001000f00` = FAILURE **0x0f** (no call settings).
- **NAS 0x0024 RX `00010600020202000100110100002105000000000000` = result `00 00 00 00` SUCCESS** — QMI/NAS stack alive, modem healthy. Ports D=67 N=56 W=60 U=59. No `rmnet_data*`, no IP (dial_poll 0–22s empty; recovery has no `ip` cmd — use `/sys/class/net` / `/proc/net/dev`).
- modem ONLINE start→end, no reboot.

**Reading:** In system Dial A→0x0e / Dial B→SUCCESS; in recovery BOTH Dial A and Dial B→0x46. **The dial payload is NOT the discriminator.** The wall is the modem's provisioning state: recovery's modem lacks **data service 4** (the CDMA/PS packet-data path; §6.20l/o), so 0xa2 ds=4 fails 0x0003 and dial returns 0x46 NO_DATA_SERVICE regardless of APN TLV. §6.20q's "no-APN dial is the fix" is DISPROVEN for recovery. The no-APN finding stands only as an accurate description of how SYSTEM dials (its profile is CDMA NON_PDP), but it does not repair recovery.

**Where this leaves the problem:** recovery must provision data service 4. In system the RIL does this by loading the CT carrier config (MCFG-by-UIM, §6.20m); in recovery aio_cell.sh boots the modem with default config. §6.20o's MCFG autoselect batch did NOT create data service 4 (likely sent too late / modem already booted with default mcfg_sw, or wrong mechanism). Next: set `mcfg_autoselect_by_uim` nv item **before** the modem loads mcfg_sw, then re-provision — or replay the system's full RIL provisioning QMI sequence (qcril_boot_payloads.txt) which is now fully available locally.

**6.20t — MCFG post-boot replay DISPROVEN: data service 4 is fixed at modem boot, not a runtime write (2026-12-16)**

**Test (modem ALREADY ONLINE, only QMI sent, no modem reboot, no adb/fastboot):** looked up svc 0xffe4 → **PRESENT** `SERVER svc=0xffe4 inst=1 node=0 port=17`. Sent the 27-msg §6.20m batch via qmi_replay: **`SEND_DONE sent=27 bad=0 drain_replies=27 span=3220ms`** (1:1 replies; MCFG token resolved). Then, WITHOUT reboot, re-sent `WDS 0x00a2 ds=4` (`10 08 00 04 00 00 00 01 00 00 00 11 01 00 02`).
- **0x00a2 RX `020100a200070002040001000300`**: result `01 00 03 00` = **result=0x0001 GENERIC_FAILURE + ext_err=0x0003 INVALID_DATA_SERVICE** — data service 4 **still does not exist**. (Baseline was a bare 0x0003; the batch perturbed WDS error semantics — result now carries 0x0001+ext0x0003 — but the service is still absent.) No `rmnet*` in `/sys/class/net`.
- MCFG replies **all carried non-zero results** — the writes did not report clean success, consistent with §6.20o.
- Device state end: recovery `_b`, subsys8=**ONLINE**, crash_count=0. QMI stack survived the 0x00a2 query. Ports this boot: W=60 D=56 N=67 U=59 PDC=72 MCFG=17 (re-enumeration mandatory every boot).
- Tooling notes for the record: `qmi_replay` takes **3 args** (`spec ports hold_s`); `qrtr_lookup` needs a service-id arg; qmi_replay RX framing is a 7-byte QMI header and result TLV = `02 04 00` + 4 value bytes.

**Reading:** data service 4 (and the MCFG carrier selection) is provisioned **by the modem firmware at modem boot** from mcfg_sw / the autoselect-by-UIM nv item. Sending the MCFG selection-policy batch to an ALREADY-BOOTED modem is a no-op for provisioning — it cannot create a data service. This closes §6.20o's "sent too late" branch: even a clean post-boot replay with the service registered and the write reaching the modem does not provision. **Fix direction: write the MCFG selection, then REBOOT THE MODEM so firmware re-reads mcfg_sw with the new policy** — i.e. set `mcfg_autoselect_by_uim`, `rmmod adsp_loader_dlkm` (clean adsp restart) → `insmod start_modem.ko` → boot=1 → wait ONLINE → re-send MCFG batch → retest 0x00a2 ds=4 then Dial B. If a modem reboot is required, the MCFG write must also be made persistent (else §6.20o's "lost after reboot" concern returns). Alternative still open: replay the system's full pre-dial RIL QMI provisioning sequence (qcril_boot_payloads.txt).

**6.20u — ★CORRECTION + BLOCKER: §6.20t's "post-boot replay" was sent to a boot-14:18 modem written at 16:02 and never rebooted; device then flipped to UNROOTED SYSTEM _b, blocking the persistence test (2026-12-16)**

**Timing correction (important, read this before §6.20t's reading):** the subagent that ran the §6.20t test established from dmesg that the modem in that boot was brought up **ONCE at uptime ~1580s (~14:18)** via `start_modem.ko` + `/sys/kernel/boot_adsp/boot`, and the MCFG 27-msg batch was sent **at 16:02 — to that already-booted modem, with no modem reboot ever performed afterwards**. So §6.20t proved exactly what it claimed (post-boot replay to an already-booted modem = no provisioning), but it was NOT the persistence test: the MCFG write had never been followed by a modem reboot. **The persistence question — "does the MCFG write reach EFS and get applied on a later modem boot" — remained OPEN at the time of §6.20t's writing.**
- STEP-1 evidence for the record: `SEND_DONE sent=27 bad=0 drain_replies=27 span=3220ms`, MCFG port=17. The `mcfg_autoselect_by_uim` message's reply could NOT be located in the captured output (grep for the `mcfg_autoselect_by_uim` path hex = 0 hits); the only reply retained by qmi_replay's HOLD phase was the LAST 0x0002 reply: `021b0002001102 010400000000 020400bc010000 1000020400000001 00000001 00000000 ...` (msgid 0x0002, len=0x0211=529, **result TLV `02 04 00 bc010000` = 0x01bc — a non-standard/nonzero code**, not `00 00 00 00`). **So the MCFG write's acceptance code is unknown/nonzero — "runtime-only vs persisted" cannot yet be attributed to write failure vs non-persistence.** qmi_replay's HOLD phase keeps only the final reply, so per-message result TLVs are not all captured — a batch-send capture must drain-and-log every reply to get each write's result.
- `/sys/kernel/subsystem/s8/` does NOT exist on this recovery image; the live path is `/sys/bus/msm_subsys/devices/subsys8/{state,crash_count,restart_level}` (real path `/sys/devices/platform/soc/4080000.qcom,mss/subsys8/`).
- toybox `grep` needs `-E` for alternation (`grep 'a\|b'` silently returns nothing).
- `qrtr_lookup` has a ~4s listen phase; calling it without waiting prints nothing.
- Baseline pre-write: dial B `WDS 0x0020` -> `02010020000e000204000100460001040000000000` = result 0x0001 ext **0x0046**, ports D=67 N=56 W=60 U=59.

**BLOCKER — device left recovery on its own and is now UNROOTED SYSTEM _b:** a subsequent subagent's device inspection found `bc=1 zygote=running recovery_pid=none slot=_b` = **system mode**, `uid=2000(shell)`, `ro.debuggable=0 ro.secure=1 ro.build.type=user`; `adb root` -> "adbd cannot run as root in production builds"; no `su` at /system/bin/su, /sbin/su, /system/xbin/su; `/data/adb/magisk` Permission denied; `adb root` is definitively unavailable (boot_b = no root, consistent with the slot map `to-system`->_a Magisk-rooted / `to-recovery`->_b). In that mode EVERYTHING the recovery chain needs is denied: `rmmod`/`insmod` = Operation not permitted, `cat subsys8/state` and `echo 1 > /sys/kernel/boot_adsp/boot` and `dmesg` = Permission denied, `mount --bind` failed, `firmware_class/parameters/path` write denied, and **`./qrtr_lookup 0x1` -> `socket: Permission denied`** — so `qmi_replay`/`qrtr_lookup` cannot even open AF_QIPCRTR. `lsmod` = `adsp_loader_dlkm 20480 0` present, `start_modem` ABSENT (the modem came up on the stock system boot path, not `start_modem.ko`). The prior MCFG write, the ONLINE modem and the 14:18/16:02 timeline are all gone with that boot.
- Tell for a future subagent: if `cat /sys/bus/msm_subsys/devices/subsys8/state` returns Permission denied, the device is in system mode, not a modem fault — the recovery domain can read it.
- Tell for `device.ps1 run aio_cell.sh` in system mode: it returns silently with `(no output)` because the script's `exec > aio.log` never reaches its logging steps — the real signal is "aio.log unchanged", not a failure message.

**Decisive test STILL TO RUN (user approved "回 recovery 重跑持久化测试"):** `adb reboot recovery` (normal reboot, not a wipe; no fastboot) -> verify root adbd + recovery -> re-push qrtr_lookup/qmi_replay/start_modem.ko/aio_cell.sh/spec_mcfg_batch.txt/spec_a2.txt to /data/local/tmp (it is cleared) + chmod 755 -> BOOT-1 `sh ./aio_cell.sh` -> MCFG write (spec_mcfg_batch.txt to `MCFG <qrtr_lookup 0xffe4>`) -> **BOOT-2 `sh ./aio_cell.sh` again** (the reboot that tests persistence) -> `./qmi_replay spec_a2.txt` with `WDS <fresh_W>` from the FRESH aio.log `D= N= W= U=` line, **without re-sending the MCFG batch** -> `00 00 00 00` = ds=4 exists = **PERSISTENCE WORKS**, then Dial B `100 WDS 0020 160100001901000435010001390100013d0100013e08000200000000000000` and check `rmnet*`. `03 00 00 00` = runtime-only/write-failed. Note qmi_replay's HOLD phase only retains the LAST reply — to get the autoselect write's result code you must capture all 27 replies, not the hold.


**6.20v — restart_level cannot be pinned: all 5 writes accepted by sysfs but the driver refuses to apply (2026-12-16)**

Subsys8 `restart_level` (real path `/sys/devices/platform/soc/4080000.qcom,mss/subsys8/restart_level`) was probed in root recovery: initial value **SYSTEM**; writing `none` / `NONE` / `0` / `disable` / `disabled` each produced NO error from `echo` but read-back stayed **SYSTEM** every time. uid=0, file mode -rw-r--r-- root — so this is a **kernel/driver-level refusal**, not a permissions issue. Because `restart_level=SYSTEM` + `kernel.panic=-1` forces a WHOLE-DEVICE reboot on any modem/subsystem crash, and it cannot be pinned away from SYSTEM via this node, **the "pin restart_level to NONE" approach is dead** (would need a device-tree/property override or a different SSR control node, not available here). Any modem-reboot test therefore carries an unavoidable whole-device-reboot risk. Also: recovery `/data/local/tmp` is tmpfs and NOT auto-created — `mkdir -p /data/local/tmp` is required before push; and recovery root is confirmed by plain `id` -> uid=0 (device.ps1's magisk probe reports ROOT=no in recovery, ignore it).

**6.20w — ★REFUTED: replaying the system's EXACT pre-0x00a2 QMI sequence does NOT create ds=4 in recovery (2026-12-16)**

**Motivation:** §6.20u showed the system's MCFG writes come AFTER its first successful `WDS 0x00a2 ds=4` (payloads L169 = 14:21:38.46; first MCFG contact 14:21:38.68), so MCFG is NOT the ds=4 creator. The real pre-0x00a2 discriminator in system is the QMI cluster payloads **L1-L169**: DMS 0x0003/0x002D (L1/L6/L137), UIM card/EF-read cluster 0x0076/0x002E/0x002A/0x0020/0x0021/0x0024/0x0039 (L11-L124), WDS 0x00AF (L21/L37), NAS 0x0045 (L85/L127), NAS 0x0034 (L132), then the NAS arm 0x006C (L142) -> 0x0002 (L147) -> 0x0070 (L149) -> 0x0003 (L154) -> 0x0075 (L159) -> 0x00CC (L164), then WDS 0x00A2 ds=4 (L169). Recovery's own aio_cell2.sh does a DIFFERENT provisioning (UIM 0x0038 USIM_BIND, DMS 0x002E, NAS 0x0033/0x0044, NAS arm 0x0002/0x0070/0x0003/0x0075/0x00CC/0x004D — several of which the system never sends before its first 0x00a2). So a local spec was built from the trace's exact TX messages (34 lines, `spec_sys_prefix.txt`, ending `WDS 00a2 100800040000000100000011010001` — note TLV 0x11 = 0x01 in the trace, not 0x02 as in the older spec_a2.txt), and a boot-only script (`boot_modem_only.sh`, adsp-clean wait + boot + ports, NO QMI provisioning) was used to boot the modem.
- **Result:** `SEND_DONE sent=34 bad=0 drain_replies=33 span=1320ms` in root recovery, modem ONLINE (`adsp_clean_wait_sec=1`, ports D=70 N=56 W=60 U=59, NO panic — the clean-wait boot path is reliable). But the **final `WDS 0x00a2` reply = `022200a200070002040001000300` = result 0x0001 ext 0x0003** — the SAME recovery failure. Replaying the system's exact pre-0x00a2 sequence does NOT fix ds=4 in recovery. Dial B correctly skipped.
- **First non-zero inside the replay:** UIM 0x002A (spec line 12, the payload-L65 89-byte EF read) -> result 0x0001 ext 0x0001. The earlier UIM 0x002A (line 6, 12-byte, payload-L26) and all of UIM 0x0076/0x002E/0x0020/0x0039/0x0024 SUCCEEDED — so recovery's UIM session is MOSTLY working, only the larger EF read fails. That is a symptom, not the cause: ds=4 is created by the modem FIRMWARE at boot and no QMI message can create it.

**Consolidated reading (4 hypotheses refuted):** (1) §6.20q/6.20s no-APN dial payload is not the fix. (2) §6.20t MCFG post-boot replay does not create ds=4. (3) §6.20u MCFG is not the creator (system sends it AFTER ds=4). (4) §6.20w the system's exact pre-0x00a2 sequence replay does not create ds=4. Plus §6.20v restart_level cannot be pinned. **Conclusion: recovery's modem boots with NO data service 4 and no available QMI mechanism (recovery's own sequence, the system's exact sequence, MCFG writes, with/without APN) creates it.** The modem boots differently in recovery (start_modem.ko + boot_adsp/boot with default firmware config vs the system PIL path with CT carrier config), and data service 4 is a firmware-boot-time construct that QMI cannot reach. The remaining (weak) lead is the UIM 0x002A large-EF-read failure, but it is more symptom than root cause.

---

## §6.20x — Decisive: the UIM 0x002A failure was a truncation artifact; a clean UIM path does NOT fix 0x00a2 (CLOSES the QMI-replay approach)

**Root cause of the "UIM 0x002A first failure" (it was OUR bug, not the modem's).**
- `qcril_boot_payloads.txt` truncates every TX byte dump at **89 body bytes**. `_check_trunc.py` (compares the QMI header `len` field vs the captured body byte count) found exactly 3 of the 34 replay lines truncated: **UIM 0x002A** (declared 166, captured 89), **UIM 0x002A** (declared 444, captured 89), **NAS 0x006C** (declared 106, captured 89).
- So we were replaying **malformed** requests: the 166B one carried TLV 0x02 declaring a 158-byte value with only 81 present. The modem rejecting it with result 0x0001 ext 0x0001 was CORRECT behaviour. §6.20w's "first non-zero = UIM 0x002A" was an artifact of our truncated spec, not a recovery/firmware difference.
- Full bytes were recovered from the raw syscall trace `qcril_boot.txt` (the raw strace `sendto` string carries the complete buffer: verified for both the 451B and 113B messages). All three corrected bodies tile as clean TLVs: 166B = 2 TLVs, 444B = 2 TLVs, 106B = 20 TLVs. Result: `spec_sys_prefix_v2.txt` (same 34 lines, 3 bodies replaced).

**Two strace-unescaping bugs that caused wrong bytes (fix before re-extracting anything):**
1. Octal escapes are **1-3 digits** (`\1`, `\20`, `\200`), not always 3.
2. **C-escapes exist**: `\n`=0x0A, `\t`=0x09, `\r`=0x0D, `\\`=0x5C, `\"`=0x22, `\a`\b`\f`\v`, `\0`. Treating `\n` as literal `n` (0x6E) silently corrupts every 0x0A byte — this is why my first pass disagreed with the payloads file on NAS 0x006C (`0x6E` vs the correct `0x0A`). After both fixes the raw extraction matches `qcril_boot_payloads.txt` byte-for-byte on the short messages.
3. (Minor) printing `len(body)//2` as a byte count is wrong — `len(body)` is already bytes.

**Experiment (general-15; user-approved "再探一次 UIM 0x002a").**
- STATE in: recovery=_b, root uid=0, subsys8=ONLINE, crash_count=0, adsp-clean boot via `boot_modem_only.sh` (**no panic**). ports DMS=71 NAS=56 WDS=60 UIM=59.
- `qmi_replay spec_sys_prefix_v2.txt rp.txt 2` → `sent=34 bad=0 drain=32 span=1320ms`.
- **All four UIM 0x002A now return result=0** (12B, 166B, 12B, 444B; reply tail `02 04 00 00 00 00 00`). The 444B batch read included the full 0x6F3A5F13/0x6F3A5F0A entries that were previously cut off.
- **WDS 0x00a2 STILL returns `022200a200070002040001000300`** = result 0x0001 ext 0x0003 — identical to §6.20w.
- Dial / rmnet steps correctly skipped (they were gated on 0x00a2 result=0).

**Verdict (now clean, no artifact left):** recovery's UIM/CardStatus path is **fully functional** — every read, including the 444-byte EF batch, succeeds. Cleaning it does **not** change 0x00a2. The 0x00a2 failure is therefore independent of the SIM/card state, i.e. it is a property of how the modem was booted, not of anything QMI can supply.

**Final conclusion — the QMI-replay approach to recovery dialing is dead.** Five independent refutations now stand: no-APN dial (§6.20q/s), MCFG post-boot (§6.20t), MCFG is not the creator (§6.20u), the system's exact pre-0x00a2 sequence (§6.20w), and — with the spec integrity bug removed — the **full, correct** system sequence (§6.20x). `ds=4` is a modem-boot-time (PIL / carrier-config) construct; recovery boots the modem via `start_modem.ko` + `boot_adsp/boot`, which never creates it, and no QMI message can.

**Implication for the product:** `recovery cellular --apn <apn>` can report SIM/registration state but cannot establish a data connection in this recovery. Any further attempt requires a different mechanism (booting the modem through the system's PIL/carrier-config path), which is out of scope for QMI replay.

**One loose end (not pursued, needs another boot if desired):** the WDS 0x00af (SET_DATA_SERVICE, spec lines 5 & 7, instances 1 and 2) replies were drained but not individually reported. If they also return non-zero, that is a direct, readable confirmation that no data service exists in recovery at all.

---

## §6.21 — AERA-Recovery has a COMPLETE dial suite; ported analysis reveals two non-QMI gaps still untested (2026-12-17)

**User directive (turn 16):** "你确定参考了AERA-Recovery的实现方式?那个不是有一整套拨号吗?" — valid: prior rounds borrowed AERA only for the UIM 0x38 AID fix (§2.1); the dial path was reverse-engineered from the system QMI trace instead.

**AERA source located:** `https://github.com/AERA-Recovery/android_device_oneplus_dodge-AERA` (OnePlus 13 "dodge" device tree), `mobile_data/` module. Sparse-cloned to `E:\MiMoProject\mix4-twrp\aera-dodge\mobile_data\`. Key files read in full: `daemon.cpp` (809L), `qmi.hpp` (134L), `sim.hpp` (97L), `modem_features.hpp`. The module README confirms live success on dodge: "restored a valid DMS IMEI, SIM-ready state, automatic selection of SIM 1, and Telia 4G data... two successful cellular-interface ping replies."

**AERA `Connect()` data-path sequence (after registration), vs Skyward `cellular.rs`:**

| Step | AERA (dodge) | Skyward (MIX 4) |
|---|---|---|
| Kernel modules | `Module("rmnet_ctl");Module("ipanetm");Module("rmnet_core")` | not done |
| IPA init | `Ipa({3,0,0,0,0,0})` + `Ipa({0x10,0,0,0,0,0})` (ioctl on `rmnet_ipa0`) | **not done** |
| Data path mgmt | **DPM 0x20** (svc 47, TLV 0x11) | not done |
| Aggregation | **WDA 0x20** (svc 26, TLVs 0x10/0x11/0x12/0x13/0x15/0x16/0x1b/0x1c/0x17) | not done |
| Bind data path | **WDS 0xA2** (TLV 0x10=u32,4+u32,ep; TLV 0x11=1B) | replayed as 0x00a2, err 0x03 |
| Set data format | **WDS 0x4D** (TLV 1={4}) | not done |
| Dial | WDS 0x20: TLV 0x14 APN (no NUL) + TLV 0x19={4}(1B) | WDS 0x20: TLV 0x14 APN (NUL) + TLV 0x19=u16 0 |
| Get IP | WDS 0x2D (TLV 0x10={0x2310}) → 0x1e/0x20/0x21/0x15/0x16/0x29 | `address()` only |
| Interface | **netlink RTM_NEWLINK creates `rmnet_aera` child of `rmnet_ipa0`** + `ip addr add` + `ip route add default` | reads `rmnet_data*`, never creates/assigns |
| Sub bind | WDS 0xAF/0xB0 + **NAS 0x45** | WDS 0xAF/0xB0, no NAS 0x45 |
| Reg wait | NAS 0x24 poll, tolerates QMI err 74, ≤45s | read-only probe, 20-40s |

**Key correction — what does and does NOT transfer to MIX 4 (SM8350):**
- **DPM 0x20 / WDA 0x20 are dodge/SM8650-specific.** Both local MIX 4 boot traces (`qcril_boot_payloads.txt`, `qcril_payloads.txt`) contain ONLY DMS/NAS/UIM/WDS — no service 47 or 26 traffic at all. AERA's DPM/WDA steps do not apply to this modem.
- **WDS 0xA2 IS the same message as the system's 0x00a2** (`100800040000000100000011010001` = TLV 0x10 [u32 4, u32 ep] + TLV 0x11 [0x01]) — byte-identical, so §6.20x's replay WAS AERA's 0xA2. Its NO_MEMORY is therefore NOT an ordering/QMI-sequence issue on this modem (the exact system pre-0x00a2 sequence was replayed and still failed).
- **But §6.20x replayed ONLY QMI messages. It never performed the two NON-QMI steps AERA does before dialing:** (1) `Ipa()` ioctls on `rmnet_ipa0` (codes 3, 0x10 = IPA channel setup), and (2) `CreateLink()` netlink RTM_NEWLINK creating the rmnet child interface. `rmnet_ipa0` does appear in recovery (Round-5j) but nothing configures the IPA/rmnet data path kernel-side.
- **Testable hypothesis (new):** the WDS 0xA2 NO_MEMORY may be because the kernel IPA/rmnet data path is not initialized in recovery (non-QMI), not because ds=4 is absent. If the IPA ioctls + interface creation are done first, 0xA2 and the dial may succeed.

**AERA modem-boot difference (larger scope, if the above fails):** AERA boots MSS itself via remoteproc `state=start` with RMTFS/TFTP storage helpers (`aera-mobile-rmtfs`/`aera-mobile-tftp`), static-NV validation, `/dev/mdmfeature` feature-map write, and OEM miscinfo — i.e. the system's PIL-style provisioning. Skyward's recovery boots the modem via `start_modem.ko` + `boot_adsp/boot`, which never provisions ds=4. If the kernel-side hypothesis fails, the only remaining path is porting AERA's modem-boot provisioning (device-specific NV/firmware offsets for MIX 4), which is a much larger effort with real crash risk (see enl2_dl).

**Source files for reference (sparse clone, `E:\MiMoProject\mix4-twrp\aera-dodge\mobile_data\`):** `daemon.cpp` (Connect L515-651, data path L591-650, bind L504-514, reg wait L577-590), `qmi.hpp` (QmiClient::Call, Tlv/Field, Discover), `sim.hpp` (UIM 0x47/0x2f/0x38/0x26).

---

## §6.22 — AERA dial PORTED into cellular.rs; corrected reading: the blocker is the MODEM BOOT, not the QMI dial (2026-12-17)

**Port done (user directive: "直接移植 AERA 拨号进 cellular.rs").** Edits to `crates/skyward/src/cellular.rs` and `crates/skyward-net/src/iface.rs`:

- **cellular.rs:** new `tlv()` helper; `ipa()` (ioctl 0x89fd on `rmnet_ipa0`/`rmnet_ipa1`, command 3) to read the data-path endpoint; `load_module()` (finit_module 275) for rmnet_ctl/ipanetm/rmnet_core; `Modem::create_interface()` (prefer existing `rmnet_data*`, else netlink-create `rmnet_aera`); `Modem::bind_subscription()` (WDS 0xaf→0xb0 + **NAS 0x45**, which Skyward never sent); `Modem::data_path()` (**WDS 0x00a2** bind + **WDS 0x004d** set-IPv4); `dial()` now loads modules, reads the IPA endpoint, runs data_path (best-effort, logs refusal), then WDS 0x0020 with **TLV 0x14 APN bytes (no NUL) + TLV 0x19 = 1-octet 0x04** (was NUL-terminated + u16 0 dual); `registration()` now returns "REGISTERING" on QMI_ERR_74 instead of a refusal; REGISTER 20s→45s; `parse_settings` reads IPv4 mask from **0x21** (was 0x1F, AERA-correct); `connect()` calls `bind_subscription(1)` best-effort before dial.
- **iface.rs:** new `pub fn create_rmnet_link(name, parent)` — RTM_NEWLINK with IFLA_LINK (parent ifindex) + IFLA_IFNAME + IFLA_LINKINFO(kind "rmnet", IFLA_RMNET_MASTER=1, IFLA_RMNET_MUX_ID=0xbc000071/0xffffffff), reusing the existing `rtnetlink()`.
- **Compiles:** `cargo check --target aarch64-linux-android -p skyward` clean (NDK r29 via CC_aarch64_linux_android). Only pre-existing warning (cellular.rs:221) remains.

**CORRECTED reading of AERA (refines §6.21 — important):**
- AERA's `Ipa({3,...})` and `Ipa({0x10,...})` are **READS** (they fetch the endpoint/pipes), not configuration. The actual data-path configuration AERA does before `WDS 0x00a2` is **DPM 0x20 + WDA 0x20**.
- **The MIX 4 has NO DPM/WDA** (both local boot traces contain only DMS/NAS/UIM/WDS). So the data-path-config step that makes 0x00a2 succeed on dodge does NOT exist on this modem.
- Therefore §6.21's "kernel IPA/interface setup is the missing non-QMI step" hypothesis is **likely wrong** — those ioctls are reads; the config is DPM/WDA (absent here). This is consistent with §6.20x: replaying the system's exact pre-0x00a2 QMI sequence (with correct bytes) still gives 0x00a2 → err 0x03.
- **The real AERA lesson is the MODEM BOOT, not the dial.** AERA's `Connect()` boots MSS itself via remoteproc `state=start` **with RMTFS/TFTP storage helpers (`aera-mobile-rmtfs`/`aera-mobile-tftp`), static-NV validation, `/dev/mdmfeature` feature-map write, and OEM miscinfo** — i.e. the system's PIL-style provisioning that creates a data-capable modem (ds=4). Skyward's recovery boots via `start_modem.ko` + `boot_adsp/boot`, which never creates it. **AERA's boot path is OnePlus-specific** (oplusreserve1 → /dev/mdmfeature, /proc/oplusVersion/prjName, oplusstanvbk.img for project 23821); the MIX 4 (Xiaomi) equivalents are unknown.

**Verdict:** the port is a faithful, compiling reference for the applicable QMI/interface portion, but analysis says it will NOT make the dial work alone — 0x00a2 is gated by a data-capable modem boot, which AERA achieves in its `Connect()` prologue that Skyward's recovery boot does not replicate. Running the ported recovery is still a valid **diagnostic** (it adds the kernel-side module-load + interface creation the earlier qmi_replay never did; if 0x00a2 still → err 0x03, the boot hypothesis is confirmed). The substantive remaining work is porting AERA's modem-boot provisioning (RMTFS/TFTP/NV/mdmfeature equivalents for MIX 4).

---

## §6.23 — ROOT CAUSE: the modem/IPA boot ("reprobe") is a TODO stub; ipa_fws is never loaded (2026-12-17)

**Decisive source-level finding (the real blocker, not the QMI dial):**

- `crates/skyward/src/main.rs` L870-877: the `[modem] reprobe` config (`devices/odin/odin.toml` L179-180 = `["4080000.qcom,mss", "soc:qcom,ipa_fws"]`) is **a TODO stub**:
  ```rust
  // TODO(modem): re-probing the modem through unbind/bind fails with an
  // IRQ conflict (the driver's remove does not free the proxy unvote
  // IRQ), so it is off until another way to start it is found.
  if let Some(modem) = &cfg.modem {
      for device in &modem.reprobe {
          skyward_sys::kmsg(&format!("modem subsystem {device} is left as the kernel left it"))?;
      }
  }
  ```
  It only logs; it never re-probes. `4080000.qcom,mss` (modem remoteproc) and **`soc:qcom,ipa_fws` (IPA firmware subsystem) are never started** in the recovery.
- `odin.toml` L21-25: the rmnet modules (`rmnet_ctl`, `rmnet_core`, `rmnet_shs`, `rmnet_offload`) ARE loaded, and the comment states the design: "The rmnet modules carry the cellular data path; they must be in **before the IPA is re-probed**, so that `rmnet_ipa3` can make the interfaces when it comes up."
- `odin.toml` L175-180: "The modem and IPA firmware subsystems: the bootloader loads them when the system boots but not when the recovery does, so their PIL firmware requests fail before the firmware is mounted. The recovery re-probes them once it is mounted."
- So: the modem may reach ONLINE (via `/sys/kernel/boot_adsp/boot`, the debug-script path, or a service), but **`ipa_fws` — the IPA data-path firmware — is never loaded**, so there is **no IPA data path** → `WDS 0x00a2` (bind data path) → `QMI_ERR_NO_MEMORY (0x03)` → dial `QMI_ERR_70 (0x46)`. This is consistent with every §6.20x-§6.20w observation and is the structural root cause, not a QMI-sequence issue.
- **AERA's solution (already read in §6.21/§6.22) is exactly the right replacement:** AERA does NOT unbind/bind — it finds the modem remoteproc (`/sys/class/remoteproc/*/name` contains "mss") and writes `"start"` to its `state` (`Write(modem+"/state","start")`), after starting the RMTFS/TFTP storage helpers. That avoids the IRQ conflict the TODO hit.

**Implication:** the fix is to implement the reprobe — boot the modem remoteproc (`state=start`, AERA's method, or `/sys/kernel/boot_adsp/boot=1` as the system does) AND load `soc:qcom,ipa_fws` (the IPA firmware subsystem) — after the firmware is mounted and the rmnet modules are in. This is the "modem 引导移植" the user directed.

**Next step proposed:** a read-only device probe (recovery boot, no writes) to map the actual sysfs: `/sys/class/remoteproc/*` (which instances, their `name` and `state`), `/sys/bus/platform/devices/4080000.qcom,mss` and `soc:qcom,ipa_fws` (their `driver`/`remoteproc` subdirs), whether `rmnet_ipa3`/`rmnet_ipa0` exist, whether `tftp_server`/`rmt_storage` are running, and current `subsys8` state. Then implement the reprobe against the real paths.

## §6.24 — Probe + attempt run: the unbind/bind reprobe is DISPROVEN; the IPA trigger is `/dev/ipa` (§6.20g), and this boot's modem came up on the kernel PIL path (2026-12-17)

**What ran:** one recovery `_b` session on 7395f737. Device left stable, `/data` mounted, modem ONLINE throughout, **no kernel panic, no self-reboot, adb never dropped**. Logs: `E:\MiMoProject\mix4-twrp\probe_attempt.log`.

TASK A (read-only probe):
- `/sys/class/remoteproc/` is **EMPTY** — this recovery build has no remoteproc instances, so AERA's `remoteproc/*/state=start` (§6.23) does not apply here.
- The modem came up via **the kernel's own `subsys-pil-tz` PIL path** (dmesg: `subsys-pil-tz 4080000.qcom,mss: modem: Brought out of reset`), **not** `start_modem.ko` + `boot_adsp/boot`.
- `soc:qcom,ipa_fws`: platform device bound to `subsys-pil-tz` (`qcom,pil-tz-generic`), an `msm_subsys` subsystem (subsys0), `state=OFFLINING`, `firmware_name=ipa_fws`, `state` file mode `0444` (**read-only — `echo start` is impossible**), `restart_level=SYSTEM`, `crash_count=0`. No `remoteproc/`, no `firmware/` subdir.
- `subsys8` (modem/mss) = **ONLINE**; QRTR live: WDS=60, DMS=71, NAS=56, UIM=59, PDC=25. IMSI present (UIM 0x20 TLV 0x11 = `00 60 02 31 0a 54 71 64 86 16` = 46011 5471648616).
- `/sys/class/net` has no `rmnet_ipa*` (only dummy0/lo/tunnels); `lsmod` shows `rmnet_*` but no ipa/ipa_fws modules; `/sys/class/firmware/` = `timeout` only — **no `ipa_fws.b0x` pending request, i.e. the firmware was never requested**; no ipa_fws load anywhere in dmesg.

TASK B (attempt: platform unbind/bind reprobe of `soc:qcom,ipa_fws`):
- `unbind` → rc=0 (driver symlink dropped, subsys0 state gone, modem stayed ONLINE); `bind` → rc=0 (dmesg: `subsys-pil-tz soc:qcom,ipa_fws: for ipa_fws segments only will be dumped`, `minidump-id not found for ipa_fws`).
- **ipa_fws stays `OFFLINING`** after a 5s settle: no firmware request, no `ipa_fws.b0x`, no `rmnet_ipa0`, no remoteproc created.
- **DISPROVEN: platform unbind/bind is NOT the fix.** The pil-tz probe only registers the subsystem (and its minidump dump registration); it never issues the firmware load. The load needs the kernel API `subsystem_get_with_fwname("ipa_fws")`.

TASK C (`qmi_replay spec_sys_prefix_v2.txt`, 34 sent / 0 bad / 34 replies, modem ONLINE throughout):
- WDS 0x00a2 → `022200a200070002040001000300` = result 0x0001 ext 0x0003 (QMI_ERR_INTERNAL). Success literal `022100a200070002040000000000` NOT seen.
- Everything else succeeded: NAS 0x34 (296B band/mode map), NAS 0x02/0x70/0x03/0x75/0xcc, WDS 0xaf, UIM 0x39/0x24/0x21/0x2a/0x76/0x2e/0x20. `DMS 0x2d` readback = 0x05 (mode 5; this run never did the 5→0 ONLINE cycle, so no enl2 crash).
- `spec_sys_prefix_v2.txt` replay is **SAFE while the modem is ONLINE** (no DMS 0x2e in it; 0 crash) — a non-destructive QMI sanity check.

**Findings:**
1. **Root cause confirmed & sharpened:** recovery never loads `soc:qcom,ipa_fws`. The modem (subsys8) boots fine and all QMI answers, but ipa_fws stays OFFLINING with no firmware request ever issued. No IPA data path → 0x00a2 err 0x03 → dial 0x46.
2. **Platform unbind/bind reprobe is DISPROVEN** — §6.23's TODO-stub replacement must NOT be "unbind/bind the platform device".
3. **`WDS 0x00a2 err=0x03` is a deterministic downstream symptom of ipa_fws being down**, not an independent fault.
4. **★ The IPA load trigger is ALREADY KNOWN and VERIFIED in recovery (§6.20g, 2026-12-15): `printf '1' > /dev/ipa`.** `/vendor/etc/init/ipa_fws.rc` = `on early-boot` / `write /dev/ipa 1`; the ipa driver write handler calls `subsystem_get("ipa_fws")` → subsys-pil-tz pil_boot → IPA ONLINE → `rmnet_ipa0` appears. §6.20g's verified dmesg: `ipa_fws: Brought out of reset` / `subsys_powerup(): pil_boot is successful from ipa_fws` / `IPA FW loaded successfully` / `IPA driver initialization was successful`; subsys0 OFFLINING→ONLINE.
5. **★ NEW this boot: the modem came up via the kernel's own `subsys-pil-tz` PIL path, not `start_modem.ko`.** Every §6.20x finding ("ds=4 is a modem-boot-time construct; `start_modem.ko` never creates it") was about `start_modem.ko` boots. Whether a **kernel-PIL-booted** modem carries **data service 4** is UNTESTED — this is the last lever.

**Next step (decisive, no rebuild, no flash):** on the current stable recovery `_b` (modem ONLINE, `/data` mounted), `printf '1' > /dev/ipa` (§6.20g's verified-safe trigger) → verify `rmnet_ipa0` + IPA ONLINE → run 0x00a2 (expect success now) → run the `WDS 0x0020` dial. Two outcomes, both decisive:
- dial → SUCCESS + `rmnet_data*` + IP ⇒ the kernel-PIL modem boot HAS ds=4, and the whole fix collapses to: recovery writes `/dev/ipa 1` after the firmware mount + rmnet modules (§6.23's stub becomes one line).
- dial → 0x46 ⇒ ds=4 is the wall regardless of modem boot path, and only AERA-style OnePlus-specific modem-boot provisioning (§6.22) remains.

## §6.25 — Decisive: kernel-PIL modem carries ds=4 and IPA powers up cleanly, but dial is still 0x46 — the wall is PS data attach, not IPA (2026-12-17)

**What ran:** one recovery `_b` session, no reboot, no crash, adb never dropped. Logs: `E:\MiMoProject\mix4-twrp\ipa_dial.log`.

**TASK A — IPA powerup via `/dev/ipa`: SUCCESS (deterministic, verified-safe):**
- `printf '1' > /dev/ipa` (uid=0) → ~5s: `rmnet_ipa0` APPEARS; subsys0 OFFLINING→**ONLINE**.
- dmesg: `subsys-pil-tz soc:qcom,ipa_fws: ipa_fws: Brought out of reset` / `IPA FW loaded successfully` / `IPA driver initialization was successful.` / **`QMI_IPA_INIT_MODEM_DRIVER_REQ_V01 response received` (modem↔IPA handshake ack)**.

**TASK B — 0x00a2: STILL err 0x03 (byte-identical `022200a200070002040001000300`), even with IPA ONLINE.**
- Fresh ports: WDS=60 (svc=0x01, inst=1, node=0 — **data service carried**), DMS=71, NAS=56, UIM=59, PDC=25.
- `qmi_replay spec_sys_prefix_v2.txt` → 34 sent / 0 bad. 0x00a2 reply byte-identical to every prior failure. Not result-0.
- **Conclusion: 0x00a2's err 0x03 is NOT (only) ipa_fws-down** — it persists with IPA ONLINE + ds=4 present. It is the missing-data-bearer symptom (§6.22: no DPM/WDA data-format path on MIX4; §6.20g: "0xa2 always err 0x03").

**TASK C — dial 0x0020: 0x46 BOTH payloads, modem intact:**
- Dial B (no APN) and Dial A (APN `ctnet@mycdma.cn`): identical reply `02010020000e000204000100460001040000000000` = result 0x0001, QMI_ERR_70 (**0x46**). No `rmnet_data0` after either. subsys8/subsys0 stayed ONLINE (no crash/SSR).

**Conclusions:**
1. **§6.20x is PARTIALLY OVERTURNED for the kernel-PIL boot:** the modem DOES carry data service (WDS svc=0x01 inst=1 present), and IPA powers up cleanly via `/dev/ipa 1`. The recovery modem is NOT as crippled as §6.20x concluded.
2. **The wall is precisely: PS data attach never completes.** The dial is accepted by WDS but returns NO_DATA_SERVICE (0x46); the modem registers on 1x (CS) only and has no data bearer. §6.20b's `true_service_status` stuck at 2 / PS attach never happening is the operative failure.
3. **IPA ONLINE removes the dial-crash risk** — prior dials without IPA crashed `enl2`; dials now leave the modem ONLINE (no SSR).
4. **The fix for §6.23's root cause is CONFIRMED: `write /dev/ipa 1`.** The reprobe stub should do this; it gets recovery to the best state automatically (IPA ONLINE, `rmnet_ipa0`). It is necessary but NOT sufficient for dialing.

**Remaining lever for the dial (PS attach) — in order:**
1. **MCFG-at-boot persistence test** (§6.20t's never-completed direction): write `mcfg_autoselect_by_uim` (CT carrier selection), then **REBOOT the modem** (clean adsp restart) so firmware re-reads `mcfg_sw` with the CT policy, then re-test the dial. This is the one lever §6.20t identified but never ran (device flipped to unrooted system). Now more relevant since IPA/ds=4 are confirmed fine. Requires a modem reboot (moderate risk — §6.20r panic history on `start_modem.ko`; but the kernel-PIL state differs).
2. Implement the confirmed IPA fix (main.rs `/dev/ipa 1`) — shippable, but does not fix the dial.
3. Document the limitation (the §6.20x fallback).

## §6.26 — The `/dev/ipa` fix is functional but the early boot firmware load fails: `firmware_class.path` is NOT honored by the PIL subsystems (2026-12-17)

**What ran:** two build+flash cycles (`general-18`, `general-20`) plus one runtime test (`general-19`). Device returned to recovery `_b` after each, no brick, nothing destructive (only `boot_b` written, only `fastboot reboot recovery`).

**general-18 (first reflash — main.rs writes `/dev/ipa 1` only):** build+flash OK (boot_b 196608KB, 5.5s). `skyward: IPA firmware subsystem powered up` kmsg at [8.356] — the `/dev/ipa` write works. But `subsys-pil-tz soc:qcom,ipa_fws: Direct firmware load for ipa_fws.mdt failed with error -2`, `ipa3_load_ipa_fw:6843 IPA FW loading process has failed result=-22`; subsys0 OFFLINING, no `rmnet_ipa0`. Cause: `firmware_class/parameters/path` empty, no `firmware_class.path` in `/proc/cmdline`.

**general-19 (runtime test):** set path=`/vendor/firmware:/vendor/firmware_mnt/image` (readback verified), `ipa_fws.mdt` EXISTS at `/vendor/firmware` (7020B, `/vendor/firmware_mnt/image/ipa_fws.mdt` absent), but re-triggering `/dev/ipa` → `ipa_fw_load_sm_handle_event:6898 ignore multiple requests to load FW`. **The IPA driver's state machine consumes only its FIRST firmware request; later triggers are ignored.** So any path fix must be in place before the first `/dev/ipa` request.

**general-20 (second reflash — main.rs sets the path, then writes `/dev/ipa 1`):** build OK (1m05s, exit 0), flash OK (7.5s). Code ran as designed: path set (readback `/vendor/firmware:/vendor/firmware_mnt/image`), `/dev/ipa` fired, ipa_fws request fired. **STILL -2:** `Direct firmware load for ipa_fws.mdt failed with error -2` → `Falling back to sysfs fallback for: ipa_fws.mdt` → `ipa_fws: Failed to locate ipa_fws.mdt(rc:-2)` → `subsys_powerup(): pil_boot failed for ipa_fws` → `ipa3_pil_load_ipa_fws:6800 Unable to PIL load FW` → `ipa3_load_ipa_fw:6843 -22`. subsys0 OFFLINING, no `rmnet_ipa0`, subsys8 (modem) OFFLINING.

**KEY findings:**
1. **`firmware_class.path` is NOT honored by the ipa_fws PIL request.** Path set correctly, `ipa_fws.mdt` at `/vendor/firmware` (the FIRST search dir), `/vendor/firmware_mnt` mounted (`/dev/block/bootdevice/by-name/modem_a`), yet -2. Hypothesis: in 5.4 qgki `firmware_class`, `fw_path` is a one-shot consumed by the first request (`regulatory.db`/adsp/aw8697/fts at 1.7–8.0s); `subsys-pil-tz` requests via a per-device `fw_priv_path` that bypasses `firmware_class.path`.
2. **The `/dev/ipa` mechanism itself WORKS** — a late manual `printf '1' > /dev/ipa` (general-17, original boot, device settled, modem ONLINE) gave IPA→ONLINE + `rmnet_ipa0` + `IPA FW loaded successfully`. The automatic early bring_up write fails only because the firmware is not reachable, at [8.3]s, through any path the PIL loader searches.
3. **Odin subsys map**: subsys0=ipa_fws, subsys1=evass, subsys2=trustedvm, subsys3=a660_zap, subsys4=cdsp, subsys5=spss, subsys6=adsp (**ONLINE**), subsys7=slpi, subsys8=modem — all OFFLINING except adsp. adsp comes up via a route independent of `firmware_class.path`.
4. **Fix direction:** place `ipa_fws.*` where `subsys-pil-tz` actually searches. The WLAN-proven location is **`/etc/firmware`** (`wlan.rs place()` → `/etc/firmware`; the WLAN firmware MUST be under `/etc/firmware` or the request takes the kernel down). Copy `ipa_fws.{mdt,elf,b00-b04}` (and the modem `mss.*`, since subsys8 is OFFLINING) to `/etc/firmware` before the `/dev/ipa` write. `wlan.rs L33` `const FIRMWARE = "/etc/firmware"` is the reference.

**Open question:** whether `subsys-pil-tz` searches `/etc/firmware` (the standard loader's default). If it does, copying there fixes both IPA and the modem. If not, the only remaining route is to patch `fw_path`/`fw_priv_path` via a boot-time (cmdline or very early) mechanism — a much larger change. This is the next decision point.

## §6.27 — ★ IPA FIX SUCCESS: subsys0=ipa_fws ONLINE + rmnet_ipa0; the blocker was a modem-partition bind-mount hiding the vendor's firmware dir (2026-12-17)

**The §6.23 root cause is now FIXED and verified on-device:** recovery bring-up places `ipa_fws.*` under `/etc/firmware` and writes `/dev/ipa 1`, and IPA comes up ONLINE automatically.

**Verified (one recovery `_b` boot, no brick, device returned to recovery):**
- `/etc/firmware/ipa_fws.mdt` → exists (7020 B); dmesg `placed ipa_fws.{mdt,elf,b00-b04} for the IPA firmware` ×7.
- `subsys0/state` → **ONLINE** (`name=ipa_fws`, stable across 3 reads).
- `ls /sys/class/net/ | grep rmnet` → **`rmnet_ipa0` present**.
- dmesg: `IPA FW loaded successfully` + `pil_boot is successful from ipa_fws` + `Brought out of reset`; prior failure lines (`Failed to locate ipa_fws.mdt(rc:-2)`, `pil_boot failed`, `result=-22`) **gone**.
- `subsys8/state` → **OFFLINING** (`name=modem`) — the modem is a SEPARATE issue, still down.

**Two fixes beyond the §6.26 handover (found by the subagent, main.rs):**
1. `std::fs::create_dir_all("/etc/firmware")` — `/etc/firmware` does not exist on a recovery until the WLAN places its firmware there; `copy` fails ENOENT for a missing parent.
2. **The placement + `/dev/ipa 1` write must run AFTER `skyward_block::fstab::mount_system_slotselect()`.** Init bind-mounts the modem partition (`modem_b`) at `/vendor/firmware`, HIDING the vendor erofs's own `/vendor/firmware` that holds `ipa_fws.*`; `read /vendor/firmware/ipa_fws.mdt` is ENOENT before `mount_system_slotselect()` unmounts it and remounts `modem_a` at `/vendor/firmware_mnt`. (main.rs L936 → L949-983.)

**Confirmed mechanisms (now fully understood):**
- `ipa_fws.*` exist only on the vendor erofs at `/vendor/firmware` (mdt 7020 B); NOT on the modem partition.
- The `subsys-pil-tz` ipa_fws request resolves via the sysfs fallback → ueventd → `/etc/firmware` (the direct-load `-2` is the normal transition, same as WLAN). Placing the files there + one `/dev/ipa 1` write brings up `rmnet_ipa0` with `subsys0` ONLINE.
- IPA driver state machine consumes only the FIRST `/dev/ipa` request; firmware must be in place before the single trigger.

**Remaining blocker (separate): `subsys8` (modem) is OFFLINING.** The modem's PIL firmware boot needs the same treatment (its `mss.*` firmware is presumably on the modem partition / a location hidden by the same mount), and it must be in place before the modem's early PIL request. This gates the §6.25 MCFG-at-boot test (which needs an ONLINE modem).

## §6.28 — Modem cannot boot in recovery (mechanism now sealed); the `/nv/item_files/mcfg` premise is REFUTED on odin (2026-12-17)

**The modem (subsys8) is OFFLINING **by design**, not by firmware placement.** Read-only probe (`general-24`, recovery `_b`):
- DT `qcom,mss@8a800000` has **NO `qcom,boot-enabled`**; NO `/sys/kernel/boot_modem` (only `boot_adsp`/`boot_cdsp`/`boot_slpi`). So the subsystem never requests `modem.mdt`. Recovery kmsg: `skyward: modem subsystem 4080000.qcom,mss is left as the kernel left it`.
- `/sys/module/subsys_restart/parameters/` lists **only `adsp` + `evass`** (no `modem`) → all 5 `restart_level` writes return `-1`; no `subsys_restart` knob exists for modem.
- `/sys/class/remoteproc/` is **empty** (no RMTFS/TFTP) → the AERA `remoteproc state=start` boot path does not apply on odin recovery.
- `subsys8/state` is `0444` read-only (cannot `echo online`).
- dmesg has **no** `placed modem.*` lines — the modem firmware is never requested at all.
- `subsys-pil-tz` for modem probed+bound **cleanly** (`waiting_for_supplier=0`, `crash_count=0`) but simply not boot-enabled.
- Firmware IS present and reachable: `/vendor/firmware_mnt/image/modem.mdt` + `modem.b00-b28` (+ `amss.bin`), `firmware_name=modem`; sysfs fallback serves from `/vendor/firmware_mnt`.
- **Only remaining trigger candidate: `/dev/subsys_modem` (char 488,8)** — msm_subsys userland control node, analogous to `/dev/ipa`. Runtime write test (`general-23`: try `1`, `modem`, `start`; poll subsys8; `qrtr_lookup` if ONLINE) was **cancelled at 21 turns with NO result** (device ops spun; no evidence obtained). Status: **unverified**, no evidence either way — do not treat as disproven, but do not assume it works.

**★ The `/nv/item_files/mcfg` premise is REFUTED on odin (`general-25`).** persist (`/dev/block/sda21`) was mounted RO at `/nv` (ext4):
- `/nv/` contains **27 flat dirs** (audio camera coresight data display fpc goodix haptics hlos_rfs iar_db keytemp lost+found mi_fp misys qxwz rfs secnvm sensors stability time uwb vpp + logs). **No `item_files`, no `mcfg` directory.**
- `find /nv -iname '*mcfg*'` → **empty**.
- Real modem NV = EFS images `modemst1`(`/dev/block/sdf3`) / `modemst2`(`/dev/block/sdf4`), magic **IMGEFS1**, **not mountable** (`mount` → Invalid argument), encrypted, no plaintext item filenames.
- `mcfg_autoselect_by_uim`(×8)/`mcfg_seg`(×1)/`mcfg_sw`(×2172) exist only as **firmware string identifiers** inside `modem_a`/`modem_b` (grep 2695 hits) — NV item *identifiers*, **not** persist files. `/nv` umounted clean (RC=0), nothing written, device stayed recovery `_b`.

**Conclusion:** §6.20m's claim ("RIL writes `/nv/item_files/mcfg/mcfg_autoselect_by_uim`") does **not** hold on odin. mcfg values live in the modem's own EFS; the only write paths are (a) modem QMI/EFS service (needs modem ONLINE) or (b) IMGEFS1 EFS decryption (no toolchain in recovery). **Recovery cellular is therefore hard-blocked at modem boot** (DT `qcom,boot-enabled` missing / no `/sys/kernel/boot_modem` / no subsys_restart modem entry / no remoteproc) — a kernel or DT rebuild is required, out of current scope. The §6.25 MCFG-at-boot test cannot run in recovery.

**Next/only meaningful verification:** boot system (slot `_b`, unrooted) and observe whether Android+RIL brings this CT SIM to data (ds=4 / an IP / ping) — distinguishes network-side capability from recovery-env failure.

## §6.29 — ★ DECISIVE: the CT datapath is PROVEN LIVE on system; recovery cellular is blocked ONLY by modem boot (2026-12-17)

**Test (`general-26`):** `recovery reboot system` from recovery `_b` → `sys.boot_completed=1` within 5s → single read-only observation → `adb reboot recovery` (45s) → confirmed back in recovery `_b`. No files/settings changed, no slot switch, red lines respected.

**Verbatim decisive evidence (system, uid=shell):**
```
gsm.sim.state=LOADED,ABSENT      gsm.network.type=NR_SA,Unknown
gsm.operator.alpha=中国电信,       (legacy gsm.data.state/pdp/reg/net.dns* all EMPTY)
17: rmnet_data3@rmnet_ipa0: <UP,LOWER_UP> mtu 1500 ... inet 100.143.191.249/30 scope global rmnet_data3
100.143.191.248/30 dev rmnet_data3 proto kernel scope link src 100.143.191.249
--- 223.5.5.5 ping statistics ---  2 packets transmitted, 2 received, 0% packet loss
rtt min/avg/max/mdev = 133.231/300.818/468.406/167.588 ms
```

**Conclusion — the network/SIM side is fully capable.** China Telecom **NR_SA** data works on this device: SIM LOADED, modem up, `rmnet_data3` carries a real `/30` IP, and ping 223.5.5.5 succeeds (2/2, 0% loss). Legacy `gsm.data.*` props are **not populated** on this Skyward system build (do not use as datapath truth; use `ip addr`/`ip route`/ping instead).

**Therefore the entire recovery-cellular blocker is reduced to ONE thing: the modem (subsys8) never boots in recovery.** (DT no `qcom,boot-enabled` / no `/sys/kernel/boot_modem` / no subsys_restart modem entry / no remoteproc / `/dev/subsys_modem` unproven; mcfg is a modem-EFS item unreachable without an ONLINE modem — §6.28.) The SIM is not the problem, the network is not the problem, the AERA-ported dial code + IPA are in place and working.

**Two candidate fixes remain, both about modem boot:**
- **(a) Cheap/unproven:** write `/dev/subsys_modem` (msm_subsys userland node, char 488,8) to trigger `subsystem_get("modem")`, with `modem.{mdt,elf,b00-b28}` placed under `/etc/firmware` first (mirroring the ipa_fws fix). If the trigger fires → modem ONLINE → exercise the existing dial code + write mcfg via modem EFS.
- **(b) Proper/DT:** rebuild the DT with `qcom,boot-enabled` added to `qcom,mss@8a800000` (and/or provide `/sys/kernel/boot_modem`), so the modem requests its firmware on its own. Larger effort, out of the current build scope.

**Device state preserved:** recovery `_b`, IPA ONLINE (subsys0), modem OFFLINING (subsys8), boot_b = working IPA fix.

## §6.30 — ★ Modem BOOTS in recovery (firmware placement works, same as IPA) but is torn down ~34ms later by a host-side restart (2026-12-17)

**Breakthrough + new wall.** Placing `modem.*` in `/etc/firmware` makes the modem boot — identical mechanism to the ipa_fws fix (§6.27). But each boot reaches ONLINE only ~30ms and is then shut down by the HOST, not by a modem panic.

**Per-cycle timeline (verbatim dmesg, `subsys_modem_test.log`):**
```
1062.319984  subsys-pil-tz 4080000.qcom,mss: modem: Brought out of reset
1062.320003  subsys-pil-tz: subsys_powerup(): pil_boot is successful from modem and waiting for error ready
1062.398783  ... Power/Clock ready interrupt received
1062.413104  soc:modem: glink-native glink->irq_name=glink-native_modem irq=337
1062.414990  adsprpc: fastrpc_restart_notifier_cb: modem subsystem is up
1062.417859  qrtr: Modem QMI Readiness RX cmd:0x2 node[0x0]
1062.418471  sysmon-qmi: ssctl_new_server: Connection established ... SSCTL   <- FULL boot done
1062.452504  adsprpc: fastrpc_restart_notifier_cb: modem subsystem is restarting  <- +34ms
1072.609567  sysmon-qmi: wait_for_shutdown_ack: [modem]: Timed out waiting for shutdown ack  <- +10.16s
1072.609598  sysmon-qmi: sysmon_send_shutdown: shutdown acknowledgment not received for modem
1072.753672  sysmon-qmi: ssctl_del_server: Connection lost ...
```
4 cycles (1019.98 / 1034.13 / 1048.25 / 1062.32), then the loop stopped; subsys8 `state=OFFLINE`, `crash_count=0`, stable.

**Interpretation — HOST-SIDE teardown, not a modem panic:** the modem completes full boot (power/clock ready, error-ready, glink IRQ, fastrpc "is up", QMI readiness, SSCTL established — a firmware panic would not reach SSCTL). Then `BEFORE_SHUTDOWN` notifiers fire (`ipa BEFORE_SHUTDOWN`) → sysmon issues a QMI shutdown → modem never acks → 10s timeout → SSCTL connection lost. That is `subsystem_restart_dev()` on the host.

**Strongest hypothesis — refcount reaches 0:** msm_subsys `subsystem_put()` → `atomic_dec_and_test(&refcnt)` → `subsystem_restart_dev()`. The trigger `__subsystem_get("modem")` fired ~0.4s after the firmware copy (`1019.373 subsys-restart: __subsystem_get(): Changing subsys fw_name to modem`); nothing in recovery holds a matching reference, so refcnt returns to 0 and the driver tears the subsystem down. Contrast: ipa_fws stays ONLINE because the in-kernel IPA driver holds its own reference.

**Confirmed facts:**
- `/dev/subsys_modem` (char 488,8, `crw-------`) writes `1`/`start`/`boot`/`modem` ALL return **rc=1 EINVAL** — it is NOT the trigger. The trigger is firmware availability: PIL direct load ENOENTs, then sysfs-fallback/ueventd load succeeds once files are present.
- Real state path: **`/sys/bus/msm_subsys/devices/subsys8/{state,name}`** (`name=modem`). `/sys/class/subsys/modem/` does NOT exist (class entries are `subsys_<name>`, no state/name files).
- Firmware set: `modem.mdt` + `modem.b00-b28` (split ELF, no `.elf`/`.mbn`); **b15 and b22 absent from source** (normal for split ELF). `/vendor/firmware_mnt` is vfat ro. `/etc`→`/system/etc` symlink; firmware lands in rootfs ramdisk (`/system/etc/firmware`), volatile, not a partition.

**Implication:** the modem path in recovery is ONE step from working — it needs a **held reference** (or `qcom,boot-enabled` so the driver keeps its own ref and never puts it). That is the §6.28 DT blocker, now with a concrete evidence-backed reason.

**Next probe:** enumerate `/sys/bus/msm_subsys/devices/subsys8/` and `/sys/devices/platform/soc/4080000.qcom,mss/` for any runtime `refcnt`/`boot_enabled`/control file (single device call).

## §6.31 — ★ Root cause CONFIRMED: modem is booted then immediately PUT (refcnt→0 → host teardown); the DTB `qcom,boot-enabled` is absent on the mss node and lives in vendor_boot.img (2026-12-17)

**A. No runtime lever exists (`general-29`).** Read-only sysfs enumeration:
- `subsys8` attrs: `state=OFFLINE`/`name=modem`/`crash_count=0` (RO); `firmware_name=modem`/`restart_level=SYSTEM`/`system_debug=reset` (RW). **No `refcnt`, no `holder`, no `boot_enabled`.**
- DT node `/sys/devices/platform/soc/4080000.qcom,mss/`: driver = subsys-pil-tz; no `boot_enabled`; only `driver_override` writable.
- `/sys/module/subsys_restart/` **does not exist** (built-in, no params); `subsys_pil_tz/parameters/` only `enable_debug`.
- `find /sys -maxdepth 6` for `refcnt*`/`boot_enabled`/`holder` → hits only in unrelated modules (rmnet_*/apr_dlkm/q6_pdr_dlkm/adsp_loader_dlkm); `boot_enabled` only at `/sys/module/watchdog/parameters/handle_boot_enabled`.
- Conclusion: **userspace cannot hold a subsystem reference via sysfs.**

**B. The DTB `qcom,boot-enabled` is CONFIRMED absent on the mss node, and it lives in `vendor_boot.img`** (host-side FDT parse of `E:\小米MIX4刷机\payload-dumper-go_64\img\vendor_boot.img`):
- 3 DTBs at `0x1c9000` / `0x23d394` / `0x2b1730` (totalsize 476052/476060/467031), all carrying `soc/qcom,mss@8a800000`.
- mss node: `compatible=qcom,pil-tz-generic`, `qcom,firmware-name=modem`, `qcom,pas-id=4`, reg `0x4080000,0x100` — **NO `qcom,boot-enabled`**.
- Same DTB's `qcom,spss@1880000` HAS `qcom,boot-enabled` (zero-length property) — proving the property format is valid and mss is simply missing it.
- The recovery's live DT matches (modem node shows `qcom,pil-tz-generic`, no boot-enabled, §6.28) → the recovery uses this vendor_boot DTB.
- boot.img (v3 header, 1580B, kernel 51MB) has **no DTB field** and no `d00dfeed` in the kernel → DTB is NOT in boot.img; it is in vendor_boot.img.

**C. Mechanism now fully closed:** firmware in `/etc/firmware` → `subsys-pil-tz` boots the modem (full glink/QMI/SSCTL) → the get-side immediately `subsystem_put()`s → refcnt→0 → `subsystem_restart_dev()` → host teardown at +34ms (`BEFORE_SHUTDOWN` → sysmon shutdown → 10s ack timeout → SSCTL lost). 4 cycles then stops. **`/dev/subsys_modem` writes are EINVAL**, but each `printf > /dev/subsys_modem` is itself an open→write→close; if the msm_subsys userland ctrl takes a reference on open and releases on close, that single shell op is one get+put cycle — explaining the boot-then-teardown.

**Two candidate fixes:**
- **(a) Hold `/dev/subsys_modem` open** (keep the fd; do NOT close) → if open() holds a subsystem reference, the modem stays ONLINE. Pure userspace, no DT edit, no vendor_boot flash, no red-line break. Test first at runtime.
- **(b) Edit vendor_boot.img DTB** — add zero-length `qcom,boot-enabled;` to `soc/qcom,mss@8a800000` (mirror spss) → subsys-pil-tz holds its own ref forever. **Requires flashing `vendor_boot` (new partition, outside the "only boot_b" red line) + AVB handling** — higher risk.

**Device state preserved:** recovery `_b`, IPA ONLINE, modem OFFLINE stable, boot_b = working IPA fix.

## §6.32 — ★ BREAKTHROUGH: opening `/dev/subsys_modem` holds the reference and the modem stays ONLINE (2026-12-17)

**The refcnt theory is CONFIRMED on-device.** Runtime test (`general-30`, recovery `_b`, firmware already placed, `firmware count=27`):
```
exec 3<>/dev/subsys_modem   ->   /tmp/hold_open.rc = OPENED
t1..t15 @2s                   ->   ALL ONLINE (>=30s held)
```
No `restarting`, no `wait_for_shutdown_ack`, no +34ms teardown in the current boot cycle. Opening `/dev/subsys_modem` calls `subsystem_get("modem")` and holds a subsystem reference, so the modem's PIL boot completes and is no longer torn down by a refcnt→0 `subsystem_restart_dev()`.

**Correction on the put-on-close check:** the test's `kill $(cat /tmp/hold.pid)` only killed the subshell parent; the `sleep 600` child inherited fd 3, so the fd never closed and the after-kill state stayed ONLINE. The put-on-close side of the theory is therefore **not** independently verified (it is not disproven either). To verify it properly the fd holder itself must be killed (`exec 3<>...; exec sleep 600`).

**Implement in main.rs** (the `else` branch of the `[modem] reprobe` loop, alongside the `soc:qcom,ipa_fws` handler):
1. `create_dir_all("/etc/firmware")`; walk `/vendor/firmware_mnt/image/` and copy every `modem*` file to `/etc/firmware/` (source is the modem partition's `image/`, NOT `/vendor/firmware/` — that one only holds `ipa_fws.*`).
2. `OpenOptions::new().read(true).write(true).open("/dev/subsys_modem")` — O_RDWR, matching the shell's `<>` that worked.
3. `std::mem::forget(handle)` — the fd is leaked on purpose so the reference lives for the recovery's whole life.

Built `F:\DevCache\skyward_new\skyward\out\skyward-odin.img` (201326592 B) with the fix and flashed to `boot_b`.

**Anomaly to resolve:** after `general-30` finished, the device was found in **`system(_b)`** (BC=1) although the subagent sent no reboot command. Likely an inactivity auto-boot in the recovery (the recovery had been up ~3h with only adb polling, which may not reset an idle timer). If it recurs after rebooting back to recovery, that is a Skyward recovery setting to fix separately — it must not fire while work is in progress.

## §6.33 — Auto-dial test: QMI services NEVER register (retry discovery over 20s); NO panic this run; system RIL still dials fine (2026-12-17)

**The `no QMI service 0x02` diagnosis was WRONG about the cause.** Run 2 (`general-33`, recovery `_b`, boot_b = firmware-placement + fd-hold + auto-dial):
- Discovery retried over the **full 20s** budget (`open_wait`, 700ms windows); result: `cellular: waiting for the modem's QMI services (wds=false dms=false nas=false uim=false)` at t=0.7s, unchanged for the whole 20s.
- Refused at kernel t=29.76s: `the modem's QMI services never all appeared on the bus (wds=false dms=false nas=false uim=false)`.
- **DMS is `0x02`** (not WDS — WDS is `0x01`): the earlier "no QMI service 0x02" meant DMS missing, and since DMS is picked first, it did not say the others were absent. This run shows **all four** absent the whole time.
- `subsys8` = **ONLINE the whole 20s** (no offline/restart); `rmnet_ipa0` stayed 0 bytes (recovery, no traffic).
- Device left recovery on its own ~63s after boot and rebooted to `system(_b)`.
- **`ro.boot.bootreason = bootloader`** — a NORMAL reboot, NOT `kernel_panic,modem`. So the §6.20-era panic is **not** reliably caused by the dial attempt; the previous `kernel_panic,modem` was likely the recovery's exit tearing down the held modem, or a transient — not reproduced this run.
- Post-reboot system: `rmnet_data1` UP with `inet 100.163.39.111/27`, rx=57359/tx=18823 (live). The system's own RIL brings cellular up fine (consistent with §6.29).

**Conclusion — the blocker is NOT discovery timing.** With firmware-placement + fd-hold, the modem PIL boots (`ONLINE`, and §6.30 showed it sends "QMI Readiness" at +2ms) but **its QMI framework never registers any service** with the QRTR nameserver. The modem is up at the PIL level but its QMI layer cannot initialize.

**Root cause hypothesis:** the modem's QMI framework reads its EFS/NV through the AP-side userspace daemons that the recovery does **not** start. The working §6.20g recipe (`boot_modem.sh`) ran `/vendor/bin/rmt_storage` (the modem's EFS proxy) + `/vendor/bin/tftp_server` + `mount --bind /skyward/persist /mnt/vendor/persist` + set `firmware_class` path, and **with that the QRTR bus had WDS=61/DMS=72/NAS=57/UIM=60**. The firmware-placement + fd-hold path starts none of them, so the modem has no EFS access → QMI never comes up.

**Fix implemented (pending test, `general-34`):** in the `4080000.qcom,mss` branch of the `[modem] reprobe` loop, call `start_modem_helpers()` before the firmware placement + fd open: spawn `/vendor/bin/rmt_storage` + `/vendor/bin/tftp_server` (LD_LIBRARY_PATH=/vendor/lib64:/system/lib64, stdio null, leak the handle), mount `/dev/block/by-name/persist` at `/skyward/persist` (best-effort) and `MS_BIND` it to `/mnt/vendor/persist`; each daemon's liveness (scan `/proc/*/comm` by name after 1.2s) is logged. Discovery budget raised to 25s (`open_wait`).

**Device state preserved:** system `_b`; boot_b = firmware-placement + fd-hold + auto-dial + `start_modem_helpers` (after the next flash).

## §6.34 — Run 3 (`general-34`): rmt_storage fix WORKS — QMI registers in 1.4s, but new blocker = SIM Absent (2026-12-17)

**Flash `boot_b` + `fastboot reboot recovery` (rmt_storage + tftp_server + persist bind added, `start_modem_helpers()`).** 120s observation, 36 samples @3s, device never left recovery, **no panic**. Logs: `cell_rmt_probe.log` / `cell_rmt_run.log`.

- dmesg: `IPA driver ready`; `QMI_IPA_INIT_MODEM_DRIVER_REQ_V01` → response @12.2s; coresight `Connection established between QMI handle and N service`.
- **`[13.12] modem services up after 1.4s (dms=0/71 nas=0/57 uim=0/60 wds=0/62)` — QMI NOW REGISTERS.** (vs §6.33: never registered.)
- `SIM Absent` → `modem set ONLINE` → `[18.73] REGISTERED CDMA_1X_EVDO` → `dialing the ctnet call` → `[18.738] refused: QMI_ERR_70 body=0204000100460001040000000000`.
- `rmt_storage`(pid 494) + `tftp_server`(495) running; `vendor_rfs` running; `rmt_storage Write /boot/modem_fs2`(3MB) done @101.9s, `/boot/modem_fs1` @214.5s — **the modem DID reach its EFS.**
- SELinux: `avc: denied {read|write} comm="rmt_storage" ... tclass=qipcrtr_socket permissive=1` (permissive, passes).
- `subsys8` ONLINE whole 120s; `rmnet_ipa0` counters all 0.

**Conclusion:** the blocker was NOT discovery timing (§6.33 said so) — with `rmt_storage`+`tftp_server`+persist bind before the modem boot, QMI registers in **1.4s**. The new immediate blocker is **`SIM Absent`** (DMS GetSIMStatus 0x31 → 0x00): no subscription → no data service → 0x46.

**§6.20w's verdict ("QMI replay is dead, 5 refutations") does NOT apply to this modem.** It was reached on a modem booted via `start_modem.ko`+`boot_adsp/boot`. §6.25 found a kernel-PIL modem *carries* ds=4; Run-3's modem is exactly the kernel-PIL path (firmware placement + `/dev/subsys_modem` fd hold). So the QMI-provisioning approach is open again.

## §6.35 — Run 4 (`general-35`): provision() fixes SIM (Absent→Ready) but the dial wall is unchanged — 0x00a2 err 0x03, dial 0x46; PS data bearer is the wall (2026-12-17)

**Implement `Modem::provision()`** (replay `spec_sys_prefix_v2.txt`: 34 lines, UIM EF-read cluster → WDS 0xaf → NAS 0x45/0x34 → ARM cluster 0x6c/0x02/0x70/0x03/0x75/0xcc → WDS 0x00a2) and **restructure `connect()`**: set ONLINE → provision → sim() (with 10s Absent→Ready poll) → PIN → wait_registered → bind_subscription → dial. Built + flashed `boot_b` + `fastboot reboot recovery`. Log: `cell_prov_run.log` (248 lines). No panic, device stayed recovery `_b`.

**Result — provision() is a net win but does not fix the dial:**
- **SIM: `Absent` → `Ready`** (was the Run-3 blocker). The UIM EF-read cluster (0x76/0x2e/0x2a/0x20/0x21/0x39) works.
- `modem services up after 1.4s` → `modem set ONLINE` → `SIM Ready` → **`REGISTERED CDMA_1X_EVDO`**.
- **`dialing the ctnet call` → `the modem refused the data call: QMI_ERR_70 body=0204000100460001040000000000`** (instant, 4ms, not a timeout). No `rmnet_data*`, no inet IP, no route (only `rmnet_ipa0`, 0 bytes).
- **provision WDS 0x00a2 → `refused QMI_ERR_3 body=02040001000300`** — the data-path bind STILL fails (TLV 0x11 = 0x01 in the spec). `UIM 0x0020` → `QMI_ERR_37`; several `qmi tx mismatch` (UIM 0x39/0x24/0x2a, NAS 0x75/0xcc) — all non-fatal, sequence continued.

**Reading:** the SIM fix does not move the dial. The wall is precisely the **PS data bearer never attaching** (CS registers on 1x/EVDO, but WDS 0x00a2 → err 0x03 and 0x0020 → 0x46). This is the same wall §6.25 concluded. The QMI-provisioning replay, on a kernel-PIL + rmt_storage + fd-hold modem, **still cannot create the data service** — it is a firmware-boot-time / carrier-config construct.

**NEW UNTESTED LEVER — the dial-time 0x00a2 uses ds=4, not ds=1:** §6.20k's system dial-time sequence is `0xa2` TLV 0x11 = `04` (data service 4), `100800040000000100000011010004`; the spec's 0x00a2 (TLV 0x11 = `01`) and `data_path()` (TLV 0x11 = `[1]`) use **ds=1**. The ds=4 variant was only ever tested on the pre-kernel-PIL (start_modem.ko) modem (§6.20o/l) — never on the current kernel-PIL + rmt_storage + fd-hold modem whose EFS is now reachable. **If the modem's EFS has the CT carrier config (now that rmt_storage serves it), ds=4 may exist and 0x00a2 may succeed.** The dial-time sequence is: 0x00a2(ds=4) → 0x00af(autoconnect, already in provision) → 0x004d(format, already in data_path) → **0x0020 Dial B** (no APN, §6.20q `16 01 00 00 19 01 00 04 35 01 00 01 39 01 00 01 3d 01 00 01 3e 08 00 02 00 00 00 00 00 00 00`). The two code changes: `data_path()` TLV 0x11 `[1]`→`[4]`; `dial()` 0x0020 → Dial B payload (CDMA NON_PDP, no APN). This is the next test.

**Device state:** recovery `_b` (stable), boot_b = firmware-placement + fd-hold + auto-dial + `start_modem_helpers` + provision().

## §6.36 — Run 5 (`general-36`): ds=4 + Dial B + ipa_link(rmnet_ipa3) make NO difference — 0x00a2 err 0x03 and dial 0x46 unchanged (2026-12-17)

**Changes (built + flashed `boot_b`):** `data_path()` TLV 0x11 `[1]`→`[4]` (data service 4, matching §6.20k's dial-time 0xa2); `dial()` 0x0020 → Dial B (no APN, CDMA NON_PDP, `16 01 00 00 19 01 00 04 35 01 00 01 39 01 00 01 3d 01 00 01 3e 08 00 02 00 00 00 00 00 00 00`); `ipa_link()` now scans `rmnet_ipa0..3` (the recovered link is `rmnet_ipa3`). Log: `cell_run5.log`.

**Result — identical to Run 4, no improvement:**
- `provision WDS 0x00a2 refused QMI_ERR_3 body=02040001000300` — **unchanged**. Subagent notes: on WDS, 0x00a2 is a data-format/data-path message and `QMI_ERR_3` = INVALID_PARAM — the TLV combination the modem still refuses; the fault is at the QMI WDS layer, not ipa (the `rmnet_ipa3` fix registered fine, `ipa3_wwan_register_netdev` OK).
- `SIM Ready` → `REGISTERED CDMA_1X_EVDO` → `dialing the ctnet call` → `refused QMI_ERR_70 body=0204000100460001040000000000`. No `rmnet_data*` (only lo/dummy/gre/tunl + `rmnet_ipa0`), no inet IP, `/proc/net/route` empty.
- `did not place modem_pr: read "/vendor/firmware_mnt/image/modem_pr": Is a directory (os error 21)` — minor, pre-existing; modem_pr is a directory on this device.

**Reading — the ds=4 / Dial B levers are now closed.** On the current kernel-PIL + rmt_storage + fd-hold + provision modem:
- The dial-time data-path bind (0x00a2, ds=4) still returns INVALID_PARAM — same as ds=1 (§6.20x). Data service 4 is not provisioned.
- The dial payload (Dial B no-APN vs APN) makes no difference (0x46 either way) — consistent with §6.20s/p.
- The subagent's "RAT/APN mismatch" note (registered CDMA_1X_EVDO, dialing ctnet LTE APN) is a possible secondary factor, but §6.20h disproved "need LTE" (system dials on 1x/EVDO) and §6.29 shows system on NR_SA — so RAT is not the wall.

**Consolidated verdict (unchanged from §6.20x/§6.25/§6.28):** recovery's modem, however booted, never completes **PS data attach** (true_service_status stuck SEARCHING, §6.20o). 0x00a2 → err 0x03, 0x0020 → 0x46, no `rmnet_data*`. The PS data bearer is a modem-firmware/carrier-config construct that QMI cannot create (MCFG-at-boot refuted on odin, §6.28). The only remaining levers are a **DTB rebuild** (`qcom,boot-enabled` on the mss node → modem booted the system's way) or **AERA-style OnePlus-specific modem-boot provisioning** (not applicable to odin). Both are out of the current red-line scope (vendor_boot flash / large port).

**Net gain this round:** provision() fixed the Run-3 blocker (SIM `Absent`→`Ready`), which is necessary for any data call and now confirmed working; ds=4/Dial B/ipa_link are faithful-to-system and harmless. But `recovery cellular --apn ctnet` still cannot establish a data connection in this recovery.

**Device state:** recovery `_b` (stable); boot_b = firmware-placement + fd-hold + auto-dial + `start_modem_helpers` + provision() + ds=4 + Dial B.

## §6.37 — Run 6 (`general-37`): MCFG-at-boot test CLOSED — write `mcfg_autoselect_by_uim` to modem EFS + reboot changes nothing; 0x00a2 err 0x03 and dial 0x46 unchanged (2026-12-17)

**The last untested lever (MCFG policy persisted to the modem's own EFS, then a real modem reboot) is now closed.** Device-side (no code change): push `qmi_replay`/`qrtr_lookup`/`spec_mcfg_batch.txt` to `/data/local/tmp`, find svc 0xffe4, `qmi_replay spec_mcfg_batch.txt ports_mcfg.txt 2`, then `fastboot reboot recovery` so the modem re-boots and re-reads its EFS. Logs: `mcfg_write_20261217.log` (write phase), `cell_mcfg_boot.log` (248 lines, post-reboot).

- **Write phase — clean:** `qrtr_lookup 0xffe4` → svc 0xffe4 inst=1 node=0 **port=17**. `qmi_replay` → `SEND_DONE sent=27 bad=0 drain_replies=27 span=3220ms`; all 27 replies `result=0` (`0201040000000000`, QMI_RESULT_SUCCESS); first reply `msgid=0x0021` (QMI_MCFG_RESET_REQ ack). Every NV item — including `/nv/item_files/mcfg/mcfg_autoselect_by_uim` — was **accepted and persisted to EFS**.
- **Post-reboot — identical to Run 4/5:** `modem services up after 1.4s` → `set ONLINE` → provision() → `provision WDS 0x00a2 refused QMI_ERR_3 body=02040001000300` (t=43.418) → `SIM Ready` → `REGISTERED CDMA_1X_EVDO` → `dialing the ctnet call` → **`refused QMI_ERR_70 body=0204000100460001040000000000`** (t=43.425). No `rmnet_data*` (only `rmnet_ipa0`, 0 bytes), `/proc/net/route` empty, no inet IP. `cellular:` did **no** redial afterwards (the modem never left CDMA registration).
- Corroboration: t=21.98–22.008 `tftp_server` wrote `mcfg.tmp` to `/vendor/persist` (AVC denied, permissive=1) — the modem's mcfg channel was live; `rmt_storage` wrote 3 MB back to `/boot/modem_fs1` at t=101.9–102.1 (EFS reachable). So the write path, the reboot, and EFS access all worked; the carrier config still did not take effect for data service.

**Reading — the MCFG-at-boot hypothesis is closed.** `mcfg_autoselect_by_uim` persisted + modem reboot does not create data service 4 (0x00a2 still INVALID_PARAM) nor let the data call establish (0x46). This is consistent with §6.28's mcfg refutation and confirms the consolidated verdict: on this recovery, however the modem is booted, **PS data attach never completes** — a modem-firmware/carrier-config construct QMI cannot create, and the CT carrier config does not activate from the EFS write alone.

**Final verdict (all levers now exhausted within the current red lines):** `recovery cellular --apn ctnet` cannot establish a data connection in this recovery. `provision()` is a retained net win (SIM `Absent`→`Ready`, required for any data call), and ds=4/Dial B/ipa_link are faithful-to-system, but the PS data bearer wall is unchanged across Runs 4/5/6. The only remaining paths — a **DTB rebuild** adding `qcom,boot-enabled` to `soc/qcom,mss@8a800000` in `vendor_boot.img` (requires flashing vendor_boot, outside the "only boot_b" red line + AVB), or **AERA-style OnePlus-specific modem-boot provisioning** (not applicable to odin) — are out of the current scope.

**Device state:** recovery `_b` (stable); boot_b = firmware-placement + fd-hold + auto-dial + `start_modem_helpers` + provision() + ds=4 + Dial B.

## §6.38 — eSIM hypothesis CLOSED (`general-40`): MIX 4 built-in CT IoT anti-theft eSIM is NOT a second subscription (2026-12-18)

User recalled the MIX 4 has a built-in anti-theft **eSIM** and asked whether it has reference value for the data-call wall. Subagent `general-40` probed the modem's UIM layer read-only (recovery, no SETs). Log: `esim_probe.log`.

- **Modem presents exactly 1 card:** `UIM 0x002F GetCardStatus` → `total_cards=1` (slot1 = physical CTNET). No slot2 reported.
- **slot2/eSIM gives no independent response:** `UIM 0x2F`/`UIM 0x47` byte-identical across the "eSIM" vs "no eSIM" interpretation — no second ICCID, no second AID.
- **`WDS 0x00B0` (GetDataServiceList/GetSubscription) read-only → TLV 0x10 = `ff 00 00 00` = unbound** — consistent with §2's "reports subscription 1" only appearing *after* an 0xAF SET.
- **Reading — hypothesis closed.** The eSIM is not a separate, dialable subscription; the modem sees one card (the physical CTNET). This does not open a new lever.

## §6.39 — AERA modem-boot enablement + Xiaomi variant (`general-38`/`general-39`): AERA is 100% userspace; no boot/kernel/DTB-level modem enablement anywhere (2026-12-18)

Two subagents investigated (a) whether AERA enables modem at build time and the reference value, (b) the AERA **Xiaomi** source adaptation. Logs: `aera_boot_investigate.log`, `aera_xiaomi_investigate.log`.

- **Build-time enablement — not present.** `BoardConfig.mk:49` `TARGET_PREBUILT_KERNEL:=kernel/prebuilts/6.6/arm64/kernel-6.6`; `aera_dodge.mk:39` `AERA_FORCE_PREBUILT_KERNEL:=1`; the org has 57 repos with **no `kernel_*`**; the manifest states "Device trees are intentionally not synced by the common AERA manifest". Bring-up is 100% userspace: `daemon.cpp:112-123` finds the mss remoteproc, `:549` writes `state=start`.
- **AERA Xiaomi variant exists:** 6 Xiaomi repos (`peridot`=POCO F6 SM8550, `dada`, `chiron`, `myron`, `garnet`, `sm84xx-common`); only `peridot` has the C++ `mobile_data/`. It uses the **same** userspace `state=start` mechanism, drops the OnePlus-specific `/dev/mdmfeature`+`oem-miscinfo`+`oplusstanvbk`, uses `by-name/modemfirmware${slot}`+`image/modem.mdt`. `init.recovery.cellular.rc` only registers the provider ("cellular data is started by the AERA UI, not during recovery boot").
- **DTB `qcom,boot-enabled` — not needed.** odin `vendor_boot` DTB: `mss@8a800000` (vb0.dts:10147) present, `compatible=qcom,pil-tz-generic`, `firmware-name="modem"`, `pas-id=0x04`, **no status (=okay)**; `ipa_fws:10273`/`ipa@1e00000:10281`/`rmnet-ipa:10265` all enabled; aliases `pil_modem`/`glink_modem`/`ipa_hw` present. Only `qcom,spss@1880000`/`qcom,spcom` have `qcom,boot-enabled` — Qualcomm's normal design (modem is userspace-triggered). `boot.img` is header v3 with **0 FDT magic** (GKI); all 3 DTBs live in `vendor_boot.img` → unreachable, but no change needed anyway.
- **Reading — the gap we lack is not solved by AERA either.** AERA never enables modem at boot/kernel/DTB level on either the OnePlus or the Xiaomi variant; the kernel-exposed mss remoteproc that we already use is the mechanism they rely on.

## §6.40 — System-side remoteproc + rmnet_ipa count (`general-41`): `/sys/class/remoteproc` EMPTY in system AND recovery; only ONE `rmnet_ipa0` (2026-12-18)

User asked to enter the system and confirm the on-device state. Subagent `general-41` booted slot `_a`, used Magisk su (uid 2000 gets `Permission denied` on `/sys/class/uio`, `/sys/class/net/*/address`, `/proc/cmdline`). Log: `sys_side_observe.log`.

- **`/sys/class/remoteproc/` is empty in system AND recovery** — no `mss` remoteproc node anywhere. The modem runs on the built-in `subsys_pil_tz`+`subsystem_restart` path — exactly what we already use. No module to load.
- **System has exactly ONE `rmnet_ipa0`** (UP, mtu 9216); `rmnet_data0..5` hang off `rmnet_ipa0`; active cellular = `rmnet_data1` = `10.80.186.62/30`, ping OK. The recollection of "three `rmnet_ipa`" is **inaccurate** — there is one.
- **Reading — the system's modem path is the same as recovery's** (no remoteproc node, one ipa). The difference is not in the boot path; it is in what the full Android RIL stack does after boot (carrier config, registration orchestration).

## §6.41 — 8-minute NR camp poll (`general-42`): 16/16 SEARCHING, NO transition — delayed-redial hypothesis CLOSED (2026-12-18)

Because the field context is "5G unstable but 4G should register", and the recovery dials immediately (~43 s after modem online), we tested whether the modem would *eventually* leave SEARCHING given time. Subagent `general-42` polled `NAS 0x24` every 30 s for 8 min without dialing. Log: `nr_camp_poll.log`.

- **16/16 samples byte-identical SEARCHING** (`02010024001c0002040000000000010600020202000100110100002105000002000000`); `true_service=2`; no CDMA→NR/LTE transition; control dial still 0x46. subsys8 stayed ONLINE, crash_count=0.
- **Reading — closed.** The 43 s auto-dial was **not** premature; 0x46 is a registration-gate error that does not clear on its own. The modem does not camp in recovery even given 8 minutes.

## §6.42 — DMS service-set gap (`general-43`): `DMS 0x17`/`0x19`/`0x37` ALL → `QMI_ERR_GENERAL(0x01)` in recovery; only `0x2d` + `NAS 0x24` succeed (2026-12-18)

Since RAT could not be set via DMS 0x37, and to characterize the wall precisely, we enumerated what the recovery modem's DMS service set actually accepts. Subagent `general-43` (read-only for 0x17/0x19; one SET on 0x37). Log: `prefmode_set.log` (+ `prefmode_poll.log`).

- **`DMS 0x19 GetPreferredNetworkMode` → `0201001900070002040001003900`** (TLV 0x02 len=4 = non-zero 0x01 = **QMI_ERR_GENERAL**).
- **`DMS 0x17 GetSupportedRat` → `0202001700070002040001003900`** — same **QMI_ERR_GENERAL**.
- **`DMS 0x37 SetPreferredNetworkMode` (=9) → `0201003700070002040001003a00`** — **QMI_ERR_GENERAL** (readback 0x19 unchanged); 8×30 s poll still SEARCHING.
- **`DMS 0x2d GetCapabilities` → success** (`0203002d000b000204000000000001010000`, DMS mode=online); **`NAS 0x24` → success** (`02040024001c...`, SEARCHING).
- **Reading — the recovery modem's DMS service set is INCOMPLETE.** The RAT/preferred-mode queries and SET that the system RIL uses are rejected outright, while capabilities and system status work. Two readings are possible: (a) the recovery modem's initialization is genuinely incomplete (firmware service set truncated), or (b) the firmware simply does not implement these messages and the wall is elsewhere. **This is exactly what `general-44` (T23) phase B discriminates by re-reading DMS 0x17/0x19 on the SYSTEM side** — if they also return GENERAL there, reading (b) is true and the service-set gap is a false alarm.

## §6.43 — NAS 0x33 LTE SET + system-side DMS A/B comparison (`general-44`, T23): DMS gap is a **FALSE ALARM** — error was misread; real code 0x39 UNSUPPORTED; PS attach (true_service=2) is the wall (2026-12-18)

Two-phase test to settle the §6.42 fork. Phase A: recovery `_b`, send `NAS 0x0033 SetPreferredRatMode` (LTE) + poll `NAS 0x24` ~3 min, dial if camped. Phase B: system `_a` (Magisk su), read-only `DMS 0x17`+`0x19`, then back to recovery `_b` for a strictly same-session A/B. Log: `nas33_sysdms.log`.

**Phase A (recovery):**
- **`NAS 0x33` SET must be split into two messages** (`TLV0x11=0x0010` LTE + `TLV0x19=0x00`); a single merged message → `MALFORMED(0x01)`. Split: `1102001000` then `19010000` → `0201003300070002040000000000` = **SUCCESS**.
- **Effect:** `NAS 0x24` TLV01 changed `02 02 02 00 01 00`(SEARCHING) → `01 02 01 02 01 08` = **REGISTERED**, but on **CDMA_1X_EVDO** — `true_service(PS)=0x02` (SEARCHING) unchanged, **never LTE/NR camp**. 6×30 s poll stable. st=ONLINE throughout, no enl2 crash. No dial (no LTE/NR camp). Same as known §6.20b state — **not a breakthrough. The LTE-preferred RAT SET is accepted but does NOT produce a PS attach.**

**Phase B (system, decisive control):**
- DMS 0x17=`0201001700070002040001003900`, DMS 0x19=`0202001900070002040001003900` → **err 0x39**, **byte-identical to recovery**. Port 89 reachable (DMS 0x2d SUCCESS).
- **Decisive control:** unknown msgid (0x99, 0x18) also returns 0x39; valid msgid (0x00, 0x2d) SUCCESS → **0x39 = QMI_ERR_UNSUPPORTED**, not a service-set gap.

**Critical correction — the §6.42 "QMI_ERR_GENERAL(0x01)" was a MISREAD.** In `0201001900070002040001003900`, the `01 00` is the **result=1 (failure)** flag; the actual error code is **0x39** (`00020400 [01 00] [39 00]`).

**Verdict — the fork resolves to (b):** the odin modem firmware (`MPSS.HI.4.3.c2`) **simply does not implement** DMS 0x17 (GetSupportedRat) / 0x19 (GetPreferredNetworkMode) in ANY environment — recovery and system are byte-identical. The "recovery DMS service set incomplete" reading is a **false alarm**. **The wall is registration/carrier-config (NAS side): PS data service (true_service=2) never attaches in recovery**, even though CS registers (CDMA_1X_EVDO) and even a successful LTE-preferred RAT SET doesn't move PS. The system modem, by contrast, camps normally (rmnet_data1 UP, dual-stack, IPv4 10.80.186.62/30) — so this is **recovery-specific**, not a firmware-wide defect.

**Remaining direction (what the system RIL does that recovery doesn't):** capture the system-side PS-attach prelude and replay it in recovery — candidates the subagent identified: `NAS 0x44` (PLMN selection, byte 0x0c), `WDS 0xa2` (SUCCESS system-side vs err 3 in recovery — a *symptom* of PS not attached, not the cause), `WDS 0x4a/0x4d`, and **dual-AID `UIM 0x39` activation** (CT SIM needs the correct AID selected for USIM/LTE vs CSIM/CDMA). MBN/EFS `mcfg_autoselect_by_uim` is already refuted (§6.37).

**Device state:** recovery `_b` (stable, confirmed by subagent); boot_b = firmware-placement + fd-hold + auto-dial + `start_modem_helpers` + provision() + ds=4 + Dial B.

## §6.44 — AERA peridot = the no-RIL QMI dial reference (`general-45`, google): UIM 0x38 (USIM provisioning) + DPM/WDA data path are the likely missing pieces (2026-12-18)

User asked to search Google (English only) for SDX60/modern-modem PS-attach debugging. The single best first-hand reference is **AERA-Recovery's Xiaomi peridot `mobile_data/`** (SM8550, raw QRTR QMI, no RIL): https://github.com/AERA-Recovery/android_device_xiaomi_peridot-AERA/blob/aera-16.0/mobile_data/session.cpp

- **AERA's order:** RMTFS(14)+TFTP(4096) helpers → `DMS 0x2e`(online) → UIM → `WDS 0xaf`+`0xb0`+`NAS 0x45` subscription bind → poll `NAS 0x24` (attached = `system[0]==1 && system[2]==1`, i.e. registered **AND packet-domain attached**, 12×750 ms) → IPA/DPM/WDA → `WDS 0xa2` → `WDS 0x4d`(TLV1={4}) → `WDS 0x85` → `WDS 0x20`(APN TLV 0x14 + TLV 0x19 {4}) → `WDS 0x22`==2 → `WDS 0x2d`.
- **Key primitive: `UIM 0x38 ChangeProvisioningState`** (sim.hpp) — if no provisioning app, set the target **USIM AID** in TLV 0x10 `{slot, aid_len, aid...}`. **Our PROVISION_SPEC only QUERIES (UIM 0x39 both AIDs), never SETS (0x38)** → SIM likely provisioned as CSIM → CS-only CDMA camp → never EPS-attach. **Matches our exact signature.**
- **AERA comment: "Legacy NAS may report detached even while LTE data is connected"** → cross-check attach with **`NAS 0x4d` GetSystemInfo** (TLV 0x14 lte[0]==2&&lte[1]==2; TLV 0x19 packet-domain). So our `true_service=2` reading may be a *false negative*.
- AERA **never sends NAS 0x44** (uses 0x34/0x4d); **no MBN/PDC load, no mcfg write** anywhere → basic PS attach does not need carrier MBN (§6.37 refutation confirmed).
- **`WDS 0x20` failure detail = TLV 0x11 (call reason)**, not the top-level error code — we must read TLV 0x11 on the 0x46 failure.
- AERA requires `rmnet_ipa0` present after `rmnet_ctl/ipanetm/rmnet_core`; sends **`DPM 0x20` + `WDA 0x20`** for the data path (we never do).
- Also missing from PROVISION_SPEC vs AERA: **`WDS 0x85`**, **`WDS 0x22`** (pkt-svc gate), **`NAS 0x4d`**.
- **Red-line conflict:** `UIM 0x38` SET was a project red line ("crashes modem"), but the evidence says it is likely the key. **User authorized unlocking it** — test in flight (`general-46`, T26).

## §6.45 — Linux-kernel-level finding (`general-47`, google.com): `rmnet_data*` is a USERSAPCE rtnetlink device, NOT kernel-created — recovery has no netmgrd/qcrild to create it; recovery kernel may also lack the rmnet link kind (2026-12-18)

User: "搜索不用限定在 recovery,本质都是 Linux 内核下,可附带搜 Linux 下的操作,最好用 google.com". Subagent ran 6 Google searches (playwright) + webfetch.

- **`rmnet_data*` are userspace-created rtnetlink devices** — the kernel only registers the link *kind*. Upstream kind string = `rmnet` (`ip link add rmnet_data0 link rmnet_ipa0 type rmnet mux_id N`); legacy Android tree `net/rmnet_data/` uses the generic-netlink family `RMNET_NETLINK_PROTO`. Source: android.googlesource.com/kernel/msm `net/rmnet_data/rmnet_data_config.c` / `_vnd.c`.
- **Driver split:** `rmnet_ipa0` = `drivers/platform/msm/ipa/rmnet_ipa.c` (compatible `qcom,rmnet-ipa`); `rmnet_data*` (MAP) = `drivers/net/ethernet/qualcomm/rmnet/`. Upstream CONFIG: `CONFIG_QCOM_IPA`+`CONFIG_RMNET`; Android tree: `CONFIG_IPA`/`IPA3`+`CONFIG_RMNET_IPA`+`CONFIG_RMNET_DATA`. **`rmnet_ipa0` existing proves only `CONFIG_RMNET_IPA`; the `rmnet_data*` kind needs the separate `CONFIG_RMNET_DATA`/`CONFIG_RMNET`.**
- **Data-path mapping is netmgrd (userspace), not kernel:** netmgrd uses DPM `SET_ENDPOINT`/`OPEN_PORT` to bind a logical MUX to a physical IPA pipe, then brings up `rmnet_dataX` after getting IP. Order: WDS start → DPM endpoint → create/UP interface → set IP/route.
- **QRTR/QMI exposure:** `net/qrtr/` (`CONFIG_QRTR`+`CONFIG_QRTR_SMD/MHI`); userspace `socket(AF_QIPCRTR,SOCK_DGRAM)`, `QRTR_PORT_CTRL=0xfffffffe`, `QRTR_TYPE_NEW_LOOKUP` to find `sq_node/sq_port`. **Our recovery direct connect is the normal path — not why the data path is missing.**
- **Error decode (libqmi/LM940):** `0x46(70) = QMI_ERR_INVALID_OPERATION` (not a param error — "operation illegal in current state"); `0xa2` err 3 = `QMI_ERR_INTERNAL` (standard enum 1=INVALID_ARG/2=NO_MEMORY/3=INTERNAL; the earlier "INVALID_PARM" label doesn't match standard enums; INVALID_PARM=0x20, INVALID_ARG=0x30). err 3 is likely a *secondary* result of no active handle, not an independent fault.
- **No-RIL userspace sequence (qmi-service/uqmi only do QMI, not the kernel interface):** ① `ip link add rmnet_data0 link rmnet_ipa0 type rmnet mux_id N` → ② `ip link set rmnet_ipa0 up`/`rmnet_data0 up` → ③ WDS `0x20` start (handle) → ④ WDS `0xa2` for IP config; **rmnet has no DHCP** → manual `ip addr add`/`ip link set mtu`/`ip route add default via GW`.
- **Verdict on `rmnet_data*` never appearing (by probability):** (1) HIGH — recovery kernel lacks the rmnet link kind (`CONFIG_RMNET_DATA`/`CONFIG_RMNET`); one command settles it: `ip link add rmnet_data0 link rmnet_ipa0 type rmnet mux_id 2` → `unknown kind` = confirmed. (2) HIGH — nobody creates the device in recovery (no netmgrd/qcrild), even if the kind exists. (3) MED — WDS `0x20` `0x46`=INVALID_OPERATION means the modem refuses the call (PS not attached), and `0xa2` err 3 is secondary. (4) LOW — IPA pipe/endpoint not built.
- **This REFRAMES the blocker:** PS attach (modem domain) and data-interface creation (kernel/userspace) are **TWO independent gaps**. Even if UIM 0x38 makes PS attach, `rmnet_data*` won't appear unless the kind exists AND someone creates the interface + sets IP/route manually (no DHCP). Passed to `general-46` (T26) to layer-test.

**Device state:** recovery `_b` (stable, confirmed by subagent); boot_b = firmware-placement + fd-hold + auto-dial + `start_modem_helpers` + provision() + ds=4 + Dial B.

## §6.46 — UIM 0x38 USIM provisioning test (`general-46`, T26, red line UNLOCKED): provisioning succeeds but PS still does NOT attach; kernel rmnet link kind IS available — two hypotheses disproven (2026-12-18)

User authorized unlocking the `UIM 0x38` red line (was "crashes modem"). Subagent ran the full AERA-referenced sequence in recovery `_b`. Log: `uim38_psattach.log`; new tools `ipa_query.c`/`nlink.c` (recovery has **no `ip` binary** — toybox only has ifconfig; a raw-netlink `nlink` tool was written instead). No modem crash, no reboot, slot untouched, device restored to recovery `_b`.

- **STAGE 1 — UIM 0x38 (AERA-exact):** payload `0102000001100e00010ca0000000871002ff86ff0389` (TLV 0x01 {00,01} sub 1 activate + TLV 0x10 {slot=1, 0x0c, USIM 12B AID}) → reply success, **NO crash** (ONLINE, crash_count=0); card status TLV 0x02 `00000000 → 01000100` (**provisioning effective**).
- **STAGE 2 — attach poll (36×5 s):** NAS 0x24 TLV 0x01 constant `02 02 02 00 01 00` (true_service=2), NAS 0x4d TLV 0x14 `02 00 00` (lte[1]=0) → **PS NOT attached**.
- **STAGE 3 — data path (corrected endpoint):** DPM 0x20 / WDA 0x20 / WDS 0xa2 / WDS 0x4d / WDS 0x85 **ALL SUCCESS** (using **measured endpoint[1]=1**, pipes[1]=2, pipes[2]=20 — the historical assumption endpoint=4 was wrong; the historical WDS 0xa2 payload `Words({4,endpoint[1]})=04,01` actually matches endpoint[1]=1). WDS 0x85 auto APN = **`cnet`**. But WDS 0x20 Dial B → **error 0x46(70)**, handle=0, **no TLV 0x11 call-reason field present**. WDS 0x22 reports "1 data interface" (no handle/IP, ambiguous).
- **STAGE 4 — kernel link kind:** `nlink add rmnet_data0 link rmnet_ipa0 type rmnet mux_id 2` → **rc=0 SUCCESS**; `nlink add rmnet_aera ... mux_id 1` → **rc=0 SUCCESS**; both kind=rmnet, parent=rmnet_ipa0, MTU 1500, UP RUNNING; `rmnet_core/ctl/offload/shs` loaded, `CONFIG_IPA3=y`.
- **Two-layer verdict:** ① PS attach = **NO** (true_service=2 throughout, lte[1]=0, dial 0x46). ② data interface creatable+UP = **YES**, but no IP (blocked by ①).
- **Reading — two hypotheses DISPROVEN:** (a) "SIM not provisioned to USIM" is NOT the (sole) cause — UIM 0x38 succeeds and provisioning becomes effective, but PS still doesn't attach. (b) "recovery kernel lacks the rmnet link kind" is NOT the cause — the kind is present and interfaces can be created and brought UP. **The wall remains: PS data domain not attaching (true_service=2).** The data-path QMI sequence (DPM/WDA/0xa2/0x4d/0x85) is now correct and succeeds; only the dial fails, and only because PS is not attached.
- **Corrected technical facts:** IPA endpoint=1 (not 4); recovery shell has no `ip` binary (need raw netlink); WDS 0x20 0x46 reply has no call-reason TLV.

**Device state:** recovery `_b` (stable, confirmed by subagent); boot_b = firmware-placement + fd-hold + auto-dial + `start_modem_helpers` + provision() + ds=4 + Dial B.

## §6.47 — Final system-RIL active-message test (`general-48`, T29): NAS 0x44 PLMN form ACCEPTED but PS still never attaches; DMS 0x10 and WDS 0x80/0x8a unusable — the last in-scope QMI SET levers are exhausted (2026-12-18)

User chose to test the remaining system-RIL active messages. Subagent ran in recovery `_b`, crash_count=0 the whole session, no reboot, device restored. Log: `nas44_ratset.log`.

- **NAS 0x44 has two shapes:** the 4-byte `01010000/01010001` forms → **MALFORMED 0x01**; only the 20-byte PLMN form (`010400cc010b001001000115010008`/`...0c`) is accepted — **SUCCESS**, replies confirm CT home PLMN `CHN-CT`/`46011`. But **PS still never attached** (36×5 s poll, true_service=2, lte[1]=0 every round).
- **DMS 0x10 SetPreferredRadioTechnology** (RAT=LTE) → **err 0x39 INVALID_OPERATION**, identical to its 0x11 readback — the pref-RAT path is a dead end on this firmware/boot; RAT preference must go through NAS 0x33, not DMS.
- **WDS 0x80 SetProfile / 0x8a SetDefaultProfile** → **err 0x47 (no-effect family)** — recognized but refused (no active PDN at this endpoint/subscription/network); cannot be used to pre-set a profile before attach.
- **Data path (reused, endpoint=1):** DPM 0x20/WDA 0x20/WDS 0xa2/0x4d/0x85 all SUCCESS; WDS 0x85 auto APN = **`ctnet`** (this run; previous run reported `cnet` — the modem reports the CT APN). Dial B → **0x46(70)**, handle=0, **no TLV 0x11**; WDS 0x22 → 1 data interface, no IP/handle.
- **Kernel links:** `rmnet_ipa0`/`rmnet_data0`(mux2)/`rmnet_aera`(mux1) UP RUNNING (nlink up rc=0); **no IPv4** (fib_trie empty, `/proc/net/route` 0 entries), no ping.
- **Verdict — PS-domain attach (`true_service` 2→1, `lte[1]` 0→2) is the SINGLE hard blocker**, and none of the in-scope QMI SET messages (UIM 0x38, NAS 0x33/0x44, DMS 0x37/0x10, WDS 0x80/0x8a, mcfg EFS) change it. The kernel rmnet side is proven-good; a future fix must target **attach**, not the data path. Ports drifted again (DMS=68, NAS=57, WDS=61, UIM=60, WDA=63, DPM=59) — re-`qrtr_lookup` every stage is mandatory.

**Device state:** recovery `_b` (stable, confirmed by subagent); boot_b = firmware-placement + fd-hold + auto-dial + `start_modem_helpers` + provision() + ds=4 + Dial B.

## §6.48 — PDC carrier-config segment replay (`general-50`, T31): all 117 PDC replies error — carrier-config activation is ALSO blocked in recovery (2026-12-18)

The end-to-end replay of `replay_spec_v2.txt` is 279.8 min (4h40m) real-time (`qmi_replay` has no time scaling). Delay breakdown: UIM 116 min (727 msgs), NAS 94 min (645), WDS 47 min, PDC 8 min (117), IMS 6 min, DMS 8 min — i.e. nearly all of the 4h40m is repetitive UIM/NAS polling already tested individually; the one genuinely untried system action is the **PDC carrier-config load, ~8 min**. User chose to replay only the PDC segment. Log: `pdc_replay.log`; `pdc_spec.txt`; `ports_pdc.txt` (**PDC=25 this boot** — drifted from 76; always re-lookup).

- **Replay (real-time, 23.61 s span):** `sent=117 bad=0 drain=116`, **100% response, no modem crash** (ONLINE/crash=0 throughout).
- **msgids:** `0x0020`×2, `0x0022`×8, **`0x0023 SetSelected`×50**, `0x0027 Activate`×1, **`0x0028` (paired config op)×50**, `0x002d`×4, `0x0033`×2. **NO `0x26 LoadConfig`** — the config bytes are already EFS-persisted (CT MBN id `b4ab0f07...`); the system relies on select/activate, not load.
- **ZERO successes — every one of the 117 replies carries an error TLV:** `0x0020`→0x3a, `0x0022`→0x11/0x01, **`0x0023`→0x11**, **`0x0027`→0x11**, **`0x0028`→0x11**, `0x002d`→0x01, `0x0033`→0x39. So the select/activate/config actions **did not take effect**; carrier config unchanged. Consistent with the standing "PDC 0x23 format unsolved" finding.
- **Attach poll (24 samples, 2 min):** byte-identical — `NAS 0x24` TLV01 `02 02 02 00 01 00` (reg=2 SEARCHING, iface=2/3GPP2, rat=2/CDMA_1X_EVDO), `NAS 0x4d` TLV0x14 `02 00 00` (lte[1]=0). **No packet-domain attach.** The modem knows the network (PLMN `46011` CT) but never registers PS in recovery.
- **Stage D (dial+IP) NOT RUN** — correctly gated off (no attach). No WDA sent.
- **Reading — the carrier-config (PDC) path is also blocked in recovery.** Combined with §6.46/§6.47: every in-scope QMI lever (UIM 0x38, NAS 0x33/0x44, DMS 0x10/0x37, WDS 0x80/0x8a, mcfg EFS, PDC select/activate) has now been tried, and none changes PS attach. The modem in recovery can CS-register but cannot be driven to PS attach or carrier-config activation by the QMI interfaces available.

**Device state:** recovery `_b` (stable, confirmed by subagent); boot_b = firmware-placement + fd-hold + auto-dial + `start_modem_helpers` + provision() + ds=4 + Dial B.

## §6.49 — AERA mobile-data partition/feasibility research (`general-51`, T32): user's "must touch other partitions" refined — provider goes in the RECOVERY image (boot_b for odin); the real constraint is kernel↔vendor-module ABI + a dedicated odin mobile_data port (2026-12-18)

User shared the AERA wiki `AERA_ENABLE_MOBILE_DATA` text ("The flag alone does not bring up a modem: the device tree must package a compatible /system/bin/aera-cellular-provider and its required helpers, firmware access and kernel interfaces"; "Hardware-specific startup and shutdown belong in the device tree"; "See infiniti and instantnoodlep for two different modem implementations; do not copy either blindly") and judged it means other partitions must be touched and it's a proprietary feature. Subagent verified against AERA source.

- **`aera-cellular-provider` lives in the RECOVERY image, not system/vendor:** `mobile_data/Android.bp` (`cc_binary { name:"aera-cellular-provider", recovery:true, required:["aera-mobile-rmtfs","aera-mobile-tftp"] }`); `device.mk` `PRODUCT_PACKAGES += aera-cellular-provider` gated by `AERA_ENABLE_MOBILE_DATA==1`; `vendorsetup.sh` exports it (literal `1`) in the selected-device guard; daemon default `helper_directory="/system/bin"`. For odin (recovery-as-boot, non-GKI) that means **boot_b ramdisk**; only for GKI vendor_boot-recovery devices (infiniti) does it land in vendor_boot ramdisk. **So the user's "must flash other partitions" is NOT strictly true — AERA writes nothing to vendor/vendor_dlkm/modem/EFS (readonly-guard.c).**
- **The real hard constraints:** (1) boot_b kernel must have `QRTR_SMD`, IPA, `remoteproc`(qcom_q6v5_mss), `UIO_RMTFS_MSM`, DTB modem nodes + `rmnet_ipa0`; (2) **installed vendor_dlkm modules (rmnet_ctl/ipanetm/rmnet_core.ko) must be ABI/signature-compatible with the recovery kernel** — AERA's own kernel almost certainly is not; the only reliable path is reusing the odin STOCK kernel; (3) **odin needs its own `mobile_data/` tree** (module names, firmware layout, IPA/QMI params differ from SM8850/SM8550) — **no SM8350 AERA tree exists** (public trees: dodge, infiniti, peridot, instantnoodlep, lighthouse only).
- **Modem transport for odin:** SM8350 integrated modem → follow the **infiniti** style (remoteproc MSS + IPA + `rmnet_ipa0`), NOT instantnoodlep's external SDX55M/ESOC/MHI. But "do not copy either blindly."
- **Reconciliation with our state:** our Skyward boot_b kernel already meets the kernel-side conditions (QRTR/IPA/rmnet/remoteproc/uio present, `rmnet_core/ctl/offload/shs` loaded, `CONFIG_IPA3=y`, `rmnet_ipa0` exists) — so the gap is NOT a missing kernel config; it is (a) a faithful SM8350-adapted mobile_data implementation (we have approximated it via cellular.rs + device tests, but the PS-attach still fails) and (b) the fact that the odin modem in this recovery cannot be driven to PS attach / carrier-config activation by any QMI interface we can reach (§6.46-§6.48).

**Device state:** recovery `_b` (stable, confirmed by subagent); boot_b = firmware-placement + fd-hold + auto-dial + `start_modem_helpers` + provision() + ds=4 + Dial B.

## §6.50 — PDC config-table diagnostic (`general-52`, T33): table is NON-empty but the factory-default config is active (not the CT MBN); PDC SETs are unusable in recovery — branch verdict = do NOT invest in the Magisk ramdisk, go to the PS-attach prelude (2026-12-18)

Read-only PDC probe in recovery to answer the §6.48 open question ("is the recovery modem's carrier-config table empty?"). Log: `E:\MiMoProject\mix4-twrp\pdc_config_list.log` (11215 B). No crash anywhere (crash_count=0 checked before stage A, before stage D, after stage D; 24×5s NAS polls byte-identical).

- **Premise overturned: 0x0021 is NOT GetConfigList.** libqmi `qmi-service-pdc.json` + `persistent_device_configuration_v01.h` define 0x0021 as **Config Change indication** (indication-only, no request/response); sending a 0x21 request always returns err=0x39 (57). The real GetConfigList = **0x0024 List Configs** (optional Token TLV 0x10 + mandatory Config-Type TLV 0x11). The §6.48 "no 0x21 in the segment ⇒ table never read" reading was wrong.
- **Table is NON-empty.** `PDC 0x0022 GetSelectedConfig` empty request → `0203002200070002040000000000` (TLV 0x02 {0,0}=SUCCESS) + indication `04010022001d000102000000111500144390fdf5ce5294ca4994076493fc0886ef4a3811` → TLV 0x11 len=0x15 = `14 4390...3811` ⇒ **Active Id = `4390fdf5ce5294ca4994076493fc0886ef4a3811`** (20 B, guint8 prefix 0x14).
- **But the Active Id is the factory/platform default, NOT the CT MBN `b4ab0f07...`** — i.e. the table is populated but the China Telecom carrier config is NOT in the active state.
- **PDC SETs unusable in recovery:** 0x23 SetSelected (system trace index 1/2) → always err=0x11 (17, MISSING_ARG) — not an index error, the select session context is not established in recovery; 0x26 Load / 0x27 Activate → 0x11; 0x28 GetConfigInfo → 0x11 (empty or TLV0x11 id) / 0x13 (TLV0x01 id). 0x24 ListConfigs cannot enumerate here (0x01 / 0x3a on all input variants). **A Magisk ramdisk cannot fix this** — it is a modem-firmware-side PDC session/context problem, not a missing-table problem.
- **TLV 0x02 decoding rule (decoded this round, reusable for ALL QMI replies on this modem):** `[type 0x02][len 2][val 4]` = `{u16 result, u16 error}`, result 0x0000=SUCCESS / 0x0001=FAILURE; error codes seen: 0x01 MALFORMED_MSG, 0x11(17) MISSING_ARG, 0x13(19), 0x39(57), 0x3a(58).
- **msgid semantics (measured):** 0x1E→0x3a · 0x20 RegisterClient→0x3a (but after sending it, a 0x22 empty GET becomes stable SUCCESS — A2 vs A3 control) · 0x21→0x39 (indication only) · 0x22→SUCCESS+Active Id · 0x23→0x11 · 0x24→0x01/0x3a · 0x25/0x29/0x2A/0x2B/0x2C/0x2D/0x30→0x01 · 0x26/0x27→0x11 · 0x28→0x11/0x13 · 0x2F/0x32/0x33→0x39 · 0x31→0x3a. MAX_MESSAGE_ID=0x2B.
- **Ports drifted again this boot:** PDC svc=0x24 node=0 port=25; **NAS port=57 (not 56), WDS port=61 (not 60)** — the services re-registered after boot; all NAS/WDS work from here on must use 57/61.
- **NAS still not attached** (the wall, unchanged): `NAS 0x24 GetAttached` TLV 0x01 = `02 02 02 00 01 00` (true_service=2), TLV 0x11 len1=00; `NAS 0x4d GetSystemInfo`: TLV 0x10 system=0 (NOT_REGISTERED_SEARCHING), TLV 0x11 network_type=0 (NO_NET), TLV 0x14 lte=`020000` (lte[0]=2, attach bit0=0), TLV 0x5f len7=`08 34 36 30 31 31 ff` ⇒ **PLMN "46011" = China Telecom** (the subagent logged "46301/中国移动" but bytes `34 36 30 31 31` are ASCII "46011" — this is a decode correction; it matches §6.47's NAS 0x44 CT confirmation).
- **No IP.** `rmnet_data0`/`rmnet_aera`/`rmnet_ipa0` exist (historical mux2) but PS attach fails ⇒ no data connection.

**Branch verdict (the decision this diagnostic existed for):【NON-EMPTY table ⇒ do NOT invest in the Magisk ramdisk; go to the PS-attach prelude】.** The "empty table needs ramdisk" hypothesis is dead: the table is non-empty and reachable (0x22 SUCCESS), so EFS supply is not the problem. The active config is only the factory default, but since (a) PDC SETs are MISSING_ARG in recovery regardless of ramdisk and (b) AERA's reference performs basic PS attach with **no** MBN/PDC load (§6.44), carrier-config selection is not the PS-attach blocker. The wall is PS attach proper. **Next experiment: the system-side PS-attach prelude — NAS 0x44 in the 20-byte PLMN form (accepted in §6.47) + dual-AID UIM 0x39** — with NAS/WDS ports 57/61.

## §6.51 — PS-attach prelude replay (`general-54`, T35): every QMI-reachable PS-attach lever is now accepted-but-ineffective — synthesized root cause = modem runs the factory-default CDMA-preferred carrier config, and PDC activation (to load the CT MBN) is broken in recovery (2026-12-18)

Replayed the system-side PS-attach prelude in recovery (`E:\MiMoProject\mix4-twrp\psattach_prelude.log`; spec `psattach_prelude.txt`; ports NAS=57/UIM=60/WDS=61/PDC=25 verified by `qrtr_lookup 0xffe4`). All three messages accepted by the modem; PS attach unchanged; no crash; device stable in recovery `_b`.

- **NAS 0x0044** `010400cc010b001001000115010008` (the so-called "20-byte PLMN form" — **actually 15 bytes / 30 hex**, TX frame len=22; the 4-byte `01010000/01010001` forms are the MALFORMED 0x01 ones) → reply `02010044003f000204000000000010220001082d4efd563575e14f...` : TLV0x02 {0,0} **SUCCESS**, TLV0x10 len=0x22 carries the CT home-network id `2d4efd563575e14f`.
- **UIM 0x0039 dual-AID** (byte-for-byte from `qcril_boot_payloads.txt` L51/L61): AID1 `0112000110a0000003431002ff86ff0389ffffffff` → `...100500044353494d` = **"CSIM"**; AID2 `0112000110a0000000871002ff86ff0389ffffffff` → `...100500045553494d` = **"USIM"** — **byte-identical to the system's behavior**, the first time the dual-AID GET is verified in recovery. `sent=3 bad=0 drain=2` / `total_replies=3`.
- **Wall unchanged** (24×5s byte-identical): NAS 0x24 = `02010024001c0002040000000000010600020202000100110100002105000002000000` → TLV0x01 len6 = `02 02 02 00 01 00` (**true_service=2**, never 1); NAS 0x4d → TLV0x10 system=`00 00` (0 SEARCHING), TLV0x11 network_type=`00 00` (0 NO_NET), TLV0x14 lte=`00 02 00` (attach bit0=0), TLV0x5f = `08 34 36 30 31 31 ff` (PLMN 46011 CT). Dial chain correctly gated off (attached=no), no WDS 0xa2/0x20 sent. `crash_count=0` throughout; `/proc/net/route` = header only; `rmnet_ipa0/rmnet_data0/rmnet_aera` exist but no IP.

**Synthesized root-cause hypothesis (explains every observation since §6.43):** the modem is running the **factory/platform default carrier config, which is CDMA-preferred** — so CS registers `CDMA_1X_EVDO` and PS/LTE never attempts attach. The China Telecom MBN `b4ab0f07...` is **EFS-persisted but NOT active** (§6.50), and **PDC activation (0x23 SetSelected / 0x27 Activate) returns MISSING_ARG in recovery** — the PDC session context is never established, which is precisely why the system-side CT config never loads here. This coherently explains: CS-only registration, PS never attaching, NAS 0x33 SetPreferredRatMode(LTE) accepted-but-no-effect (§6.43), and AERA's different outcome on SM8850 (its factory default is apparently LTE-capable; odin's is CDMA-preferred for a CDMA carrier).

**Next levers (each needs user decision):** (A) **fix PDC 0x20 RegisterClient** — it currently returns 0x3a (wrong payload/format); if it SUCCEEDs, 0x23/0x27 may work and the CT MBN can be activated → directly tests the root-cause hypothesis; (B) NAS 0x32/0x33 LTE-only RAT forcing (low expected value per §6.43); (C) port AERA's `mobile_data` to odin (skip its remoteproc `Capability()` gate, reuse our subsys_pil_tz boot — big investment, §6.49); (D) conclude recovery-side PS attach is not reachable via QMI alone and document it as an environment limitation.

## §6.52 — Option A is dead (`general-55`, T36), and the target RAT is actually 5G NR_SA — our "attached" criterion has been reading the wrong field (2026-12-18)

Tested the QMI_CTL-handshake hypothesis. Log: `E:\MiMoProject\mix4-twrp\qmictrl_pdc.log`. No crash, device stable recovery `_b`, ports PDC=25/NAS=57/WDS=61/UIM=60.

- **QMI_CTL control service is dead in recovery:** `svc=0x00 node=0 port=0` exists as a QRTR placeholder but GetVersionInfo 0x0020 / GetClientId 0x0021 / SetClientID 0x0028 all get **zero replies** (`drain=0`). A QMI control handshake cannot be established here.
- **PDC 0x20 RegisterClient:** any client_id form (system 4-byte `01040001000000`/`01040002000000` or 1-byte `01010001`/`01010002`) → **0x3a**; **empty payload → "SUCCESS" but vacuous** (no client actually registered) — so the later 0x23 SetSelected has no client to bind and always returns 0x11. **The "0x20 SUCCESS" is a false success; it is not a valid registration criterion.**
- **PDC 0x23 (both client form `1604...` and full MCFG-write form, client 1/2/3) and 0x27 Activate → all 0x11 (5× each for 0x27).** No attach. **Hypothesis A (QMI_CTL handshake missing) is DEAD** — and with it, the PDC client/activation path is now fully closed: there is no way to activate the CT MBN via QMI PDC in this recovery.
- **Tooling gotcha (worth promoting):** `qmi_ind`'s `0x20:payload` colon-form **silently drops the payload** (always len=7, returns `00000000`); only the two-argument form `qmi_ind 0 25 0x20 <hex>` carries it. All 0x20 conclusions here were cross-verified with `qmi_replay` (line spec) + the two-arg form.
- **No system "attached" reference in the ground truth:** `qcril_boot_payloads.txt` contains **no NAS 0x24 GetAttached and no NAS 0x4d GetSystemInfo** — the system RIL never polls these; it relies on NAS **indications**. The best project-wide observed value is `nas33_sysdms.log`: TLV0x01=`01 02 01 02 01 08` (CS attach=1 only, PS field 0x02) — **the PS-attach criterion has never been met in any capture, system or recovery.**

**DECISIVE REFRAME — the target RAT is 5G NR_SA, not LTE:** `system_cell.log` (system, working) shows `gsm.network.type=NR_SA,Unknown` and a live data path: `rmnet_data3@rmnet_ipa0` = **100.143.191.249/30**, route `100.143.191.248/30`, ping 223.5.5.5 2/2 OK. So the system registers **NR_SA (5G standalone)** — and **every recovery probe so far has been judging "attach" from the LTE attach bit (NAS 0x4d TLV 0x14) and the CS `true_service` byte, which are the WRONG fields for a 5G carrier.** The modem is SM8350/SDX60M = 5G-capable.

**The untried lever this reveals:** the system's **actual** `NAS 0x0033 SetPreferredRatMode` payload is **`1d0800ffffffef00000000`** (TLV 0x1d, 8-byte RAT mask; `qcril_boot_payloads.txt` L1592/L1734, `replay_spec_v2.txt` L697/L752) — **completely different from §6.43's LTE-form payload (`1102001000`+`19010000`) that we already tried.** We have **never sent the system's real RAT-mode payload in recovery**. Next experiment: send NAS 0x33 `1d0800ffffffef00000000` → poll NAS 0x4d looking at the **NR/5G registration fields** (not the LTE bit) → if registered, dial. NAS 0x33 is a SET and needs user authorization.

## §6.53 — NAS 0x33 with the system's real RAT mask: accepted, still no registration; mcfg/EFS carrier autoselect is present but inert (`general-56`, T37); consolidated wall (2026-12-18)

**Result: no registration, no IP, no crash.** Log `E:\MiMoProject\mix4-twrp\nas33_sysrat.log`. NAS 0x0033 `1d0800ffffffef00000000` sent twice (500 ms apart, as the system does) → both replies `0201003300070002040000000000` = **result=0 SUCCESS**. 36×5s poll of NAS 0x4d: **all 37 payloads byte-identical** — TLV0x11 network_type stuck at `0000` (0 NO_NET), no 5G/NR TLV ever appears, NAS 0x24 true_service stuck at 2 (SEARCHING), PLMN 46011 present in 0x19/0x5f (= "network known", NOT "registered"). Dial chain not run (criterion unmet). `recovery cellular --regstate` final state = **SEARCHING CDMA_1X_EVDO**. crash_count=0 throughout.

**Two tooling corrections worth promoting:**
- **`qrtr_lookup 0xffe4` is NOT a port-discovery entry point** — it looks up one svc id and returned `port=17` this boot, which the subagent first misread as "non-QMI". It is actually the **MCFG service** (see below). Port enumeration must use the full scan `qrtr_lookup 0 12`. Measured this boot: **NAS=57, WDS=61, UIM=60, DMS=68, WDA=63, DPM=59, MCFG=17**.
- **QMI replies on this boot carry a 1-byte pad** — each TLV is `type(1)+len(1)+value(len)+pad(1)`. A naive no-pad parse misaligns the fields (it even produced phantom 0x30/0x33 TLVs). Self-check: TLV types must ascend strictly and consume exactly n bytes. **⚠ Some earlier §6.50/§6.51 NAS 0x4d field reads predate this correction and should be treated as unverified.**

**The carrier-config autoselect mechanism is present in EFS but inert in recovery.** From `mcfg_write_20261217.log` and `cell_mcfg_boot.log`: MCFG `0x0021` RESET_REQ then a run of **`0x0002` QMI_MCFG_NV_ITEM writes including `/nv/item_files/mcfg/mcfg_autoselect_by_uim`** — all replies `result=0x0000`, i.e. **the NV writes were accepted by the modem and persisted to EFS** (that is the source of the "CT MBN b4ab0f07 / autoselect_by_uim" note). So the flag telling the modem to *auto-select the carrier config from the UIM* is written and durable. `cell_mcfg_boot.log` L217-220 also shows `tftp_server` writing `mcfg.tmp` to `vendor_persist_rfs_file` (SELinux **denied but permissive=1**, so it proceeds). **Yet the recovery modem never applies it** — it keeps SEARCHING on CDMA. The autoselect is evidently applied by a system daemon path (mcfg/qcril), not by the NV write alone.

**Consolidated wall after §6.43–§6.53:** the recovery modem boots ONLINE (subsys_pil_tz, 29 firmware files, modem.mdt/b02..b28 + ipa_fws), reads the SIM, and then sits in SEARCHING (CDMA_1X_EVDO). Every message-level lever is exhausted:

| Lever | Outcome |
|---|---|
| UIM 0x38 provisioning | SUCCESS, no effect (§6.46) |
| NAS 0x44 PLMN form | SUCCESS, no effect (§6.51) |
| UIM 0x39 dual-AID CSIM/USIM | byte-exact to system, no effect (§6.51) |
| NAS 0x33 RAT mode (LTE form, §6.43) | SUCCESS, no effect |
| NAS 0x33 RAT mode (**system's real mask**, §6.53) | SUCCESS, no effect |
| PDC carrier-config activate (0x23/0x27) | 0x11 MISSING_ARG; 0x20 RegisterClient 0x3a (§6.52) |
| QMI_CTL control handshake | svc=0x00/port0 **zero replies** (§6.52) |
| MCFG NV `mcfg_autoselect_by_uim` | accepted & persisted to EFS, **inert** (§6.53) |
| DMS 0x10 | 0x39 unsupported |
| WDS 0x80/0x8a | 0x47 no effect |

**Verdict:** the gap is **not** a missing QMI message — the modem accepts the system's own payloads and simply does not register. It is structural: carrier registration in the system is produced by the **daemon stack** (mcfg/qcril/netmgrd doing the config application, client registration and data-path setup), which recovery cannot reproduce with raw QMI. **Next realistic paths:** (C) port AERA's `mobile_data` full provider daemon to odin (§6.49 — big investment, and §6.44 says it does no MBN/PDC load, so it faces the same carrier wall), or (D) declare recovery-side PS attach unreachable on odin and document the limitation.

## §6.54 — AERA odin port: phase-0 plan delivered, and its honest verdict = the port fixes the dial state machine but does NOT break the carrier wall (2026-12-18)

User chose path (C). Phase-0 (research only, no device / no build) plan: **`E:\MiMoProject\mix4-twrp\aera_odin_port_plan.md`** (26 KB / 171 lines). Sources cloned read-only to `aera_src\`: `peridot` (`android_device_xiaomi_peridot-AERA`, the only Xiaomi tree with a complete C++ mobile_data) + `infiniti` (`android_device_oneplus_infiniti-AERA` — note: **OnePlus, not Xiaomi**; the `xiaomi_infiniti-AERA` name 404s) + `ext_{qrtr,rmtfs,tqftpserv}` + `android_bootable_recovery/aera_mobile/client.hpp`; all on branch `aera-16.0`, no tags, **no odin/SM8350 tree in the org** (57 repos enumerated).

**Adaptation points (peridot/SM8550 → odin/SM8350, all measured):** modem control `/sys/class/remoteproc` → **`/sys/bus/msm_subsys/devices/subsys8`** (`/sys/class/remoteproc/` empty ⇒ AERA's `Capability()` fails at step 1, must be bypassed); state values `offline/running/crashed` → **`OFFLINE/ONLINE` (uppercase, read-only file)**; firmware `modemfirmware${slot}` → **already-mounted `/vendor/firmware_mnt/image`** (`modem.mdt`+`b00..b28`); IPA **endpoint[1]=1, pipes[1]=2, pipes[2]=20** ⇒ DPM hardware line **`{4,1,2,20}`**; modules `rmnet_ctl/ipanetm/rmnet_core` → **`rmnet_ctl/rmnet_core/rmnet_offload/rmnet_shs`** (odin has no `ipanetm`); no mdmfeature. Kernel must stay stock **`5.4.259-g8cc268997371`** (vermagic `... mod_unload modversions aarch64`); the provider is userspace so only `.ko`s need CRC matching.

**Two porting decisions:** (1) modem start via **subsys_pil_tz** (`echo 1 > /sys/kernel/boot_adsp/boot`; `/dev/subsys_modem` writes return EINVAL) — bypasses the remoteproc `Capability()` gate; (2) **reuse vendor `rmt_storage` + `tftp_server` instead of AERA's `aera-mobile-rmtfs`/`tftp`** — odin has no evidence of the `rmtfs` UIO device AERA's `sharedmem-uio.c` needs. Decision 2 shrinks the port surface to just `aera-cellular-provider` (`daemon.cpp`+`runtime.cpp`+`session.cpp` + `qmi/sim/nr.hpp` + `client.hpp` + an rc file).

**The plan's honest verdict (must be delivered verbatim):** the port is **"把拨号状态机做对"的必要非充分步骤**. Replaying the existing Skyward dial path gives `REGISTERED CDMA_1X_EVDO` with **WDS 0x00a2 → QMI_ERR_3 (0x03)** and **WDS 0x0020 → QMI_ERR_70 (0x46)** across repeated tests, **and this reproduces even after correcting IPA endpoint to 1** — so endpoint is not the cause; the cause is the **missing carrier MBN/PDC configuration** (modem has no LTE carrier profile ⇒ defaults to CDMA_1X_EVDO ⇒ IPv4 data calls rejected). AERA does no MBN/PDC load (§6.44), so the port **cannot be promised to break the wall**.

**The lever the plan does surface** (untested, out of AERA's scope): loading the carrier config via **QMI PDC 0x50 + mcfg**. Notably the **MCFG service IS reachable and writable** in recovery — port 17, `mcfg_autoselect_by_uim` NV writes accepted and persisted to EFS (§6.53) — so the MCFG carrier-load path is the one carrier-wall lever that has *not* been exhausted, unlike PDC SETs (§6.52) and QMI_CTL (§6.52). **Recommendation: investigate the MCFG carrier-load trigger as a cheap prerequisite before investing in the full AERA port.**

## §6.55 — MCFG carrier-load trigger probe: the service is opaque (0xffe4 = Qualcomm-proprietary, no open-source table) — the carrier wall is now confirmed on EVERY reachable QMI path (`general-58`, T39) (2026-12-18)

Probed MCFG (svc 0xffe4, node0 port17) for a carrier-load trigger. Log: `E:\MiMoProject\mix4-twrp\mcfg_carrier_probe.log`. No crash, device stable recovery `_b`.

- **`MCFG 0x0001 GetSupportedMessages` is non-discriminating / untrustworthy:** it claims set `{0x0001, 0x0039}`, but the modem answers **every** MCFG msgid (including bogus 0x0099 / 0x0fff, and known-good 0x0021 RESET) with the **same canned tail** `0007 0002 0400 0100 3900` (0x0002 NV_ITEM differs → `...0100 1100`). The modem does not reject unknown msgids on this service, so enumeration cannot be trusted.
- **`0xffe4` is a Qualcomm-proprietary service with no open-source message table**: no `qmi-service-mcfg.json` exists in libqmi `data/` (404 on both freedesktop main and GitHub raw); `aera_src`, `skyward-odin-src`, `kheaders` also lack MCFG definitions. The only MCFG msgids ever observed: **0x0002 (NV_ITEM SET)** and **0x0021 (RESET)** — **no carrier load/activate msgid is identifiable**.
- Per the pre-declared rule ("if the message form is uncertain, STOP and report, don't guess"), no carrier SET was attempted. Modem stayed ONLINE, crash_count=0.

**Now confirmed on every reachable QMI path:** PDC SETs (0x23/0x27 → 0x11, §6.52), QMI_CTL control (zero replies, §6.52), **MCFG carrier-load (opaque/proprietary, §6.55)**, NAS 0x33 RAT mode (accepted, no effect, §6.53), mcfg_autoselect_by_uim NV (persisted, inert, §6.53). **The carrier wall (missing MBN/PDC carrier profile ⇒ modem defaults to CDMA_1X_EVDO ⇒ IPv4 data calls rejected) is not addressable through any QMI service reachable in this recovery.** Remaining honest options: (C) build the AERA port anyway — it validates the dial state machine but, per §6.54, cannot be promised to break this wall; (D) declare recovery-side cellular data unreachable on odin and document the limitation.

## §6.56 — Path (C) executed: the odin `aera-cellular-provider` is BUILT — verified fully-static aarch64 ELF, no carrier-wall fix (`general-59`, T1.1 done) (2026-12-18)

User reconfirmed path (C). The full port + static build was delegated to `general-59`. **Deliverable produced and independently re-verified:**

- **`E:\MiMoProject\mix4-twrp\mobile_data_odin\aera-cellular-provider`** — **8,460,528 bytes**, unstripped.
- `file`: `ELF 64-bit LSB executable, ARM aarch64, version 1 (SYSV), statically linked`.
- `readelf -h`: `Type: EXEC`, `Machine: AArch64`. `readelf -d`: **"There is no dynamic section in this file."** — *stronger* than the requirement of no libcutils/libcrypto NEEDED; there is no `.so` dependency at all. `readelf -s | grep ' U '` empty (zero unresolved).
- Odin markers present in the binary: `msm_subsys/devices/subsys8`, `boot_adsp/boot`, `/vendor/firmware_mnt/image`, `rmnet_shs`, `rmnet_offload`; peridot leftovers **absent** (`ipanetm`=0, `modemfirmware`=0). `__system_property_get`/`_set` resolved; `property_get`/`property_set` inlined.
- Full report: `E:\MiMoProject\mix4-twrp\aera_port_build_report.md`. Logs: `aera_build.log`, `aera_verify.log`, `aera_sanity.log`.

**Build environment (WSL Ubuntu-24.04), the recipe that works:**
- The NDK at `~/android-ndk-r29` is a **symlink** to `/mnt/f/DevCache/android/sdk/ndk/android-ndk-r29`. Its **Linux prebuilt is incomplete** — `prebuilt/linux-x86_64` has no `bin/` and no clang binary (so `aarch64-linux-android33-clang` does not exist on the Linux side; a glob that appears to match actually resolves to `windows-x86_64`). The **Windows prebuilt is complete** (`clang.exe` 126 MB, `ld.lld.exe`).
- Build by running the Windows wrapper through WSL interop: `CXX=/mnt/f/.../windows-x86_64/bin/aarch64-linux-android33-clang++` (a bash wrapper that execs `clang.exe`).
- **`--sysroot` and every source/output path must be WINDOWS paths** (`F:/...`, `E:/...`, forward slashes). Handing clang.exe a WSL path `/mnt/f/...` silently resolves to nothing → the tell-tale `fatal error: 'vector' file not found`.
- Exact command: `"$CXX" --sysroot=F:/DevCache/android/sdk/ndk/android-ndk-r29/toolchains/llvm/prebuilt/windows-x86_64/sysroot -static -O2 -std=c++20 -I"$D" -I"$D/vendor" -o "$D/aera-cellular-provider" "$D/daemon.cpp" "$D/runtime.cpp" "$D/session.cpp" "$D/vendor/jsoncpp.cpp" "$D/vendor/sha256.c"` (rc=0).
- **Never pass `-lpthread` / `-ldl`** on bionic — those libraries are merged into `libc`; `-static` alone via `clang++` (which auto-links `libc++_static.a`) is correct. The first attempt failed exactly on `-lpthread`.
- The WSL MCP terminal **mangles any output adjacent to a Windows-exe invocation**: redirect to `/tmp/x.log 2>&1`, then read it in a *separate* command.

**Vendored (no libcutils / libcrypto / shared so):** jsoncpp 1.9.5 — its amalgamation `dist/*` is gitignored upstream and absent from GitHub's auto-generated release tarballs (both raw URLs and the tarball 404), so the `src/lib_json` fallback was used (10 headers under `vendor/json/`, the three `lib_json/*.cpp` concatenated into `vendor/jsoncpp.cpp`). SHA256 — only the one-shot `SHA256()` + `SHA256_DIGEST_LENGTH` is used, so a minimal FIPS 180-4 implementation was written and validated against known vectors including the 56/57/64-byte padding boundaries vs `sha256sum`. Property shim — `vendor/cutils/properties.h` maps `property_get`/`property_set` onto bionic `__system_property_get`/`__system_property_set`; note bionic defines `PROP_VALUE_MAX`, **not** `PROPERTY_VALUE_MAX`, so the shim must define the latter.

**Odin diffs applied (plan §5):** `Capability()` drops the remoteproc empty-check for `access(subsys8/state)`; `ModemPath()` → `/sys/bus/msm_subsys/devices/subsys8`; state strings `offline/running/crashed` → `OFFLINE/ONLINE`; `Module()` → `rmnet_ctl/rmnet_core/rmnet_offload/rmnet_shs`; `PrepareFirmware()` uses `/vendor/firmware_mnt/image` directly (no partition mount, verifies `modem.mdt`); `StartModem()` drops `Spawn(rmtfs/tftp)`, waits for vendor QRTR 14/4096 and triggers `echo 1 > /sys/kernel/boot_adsp/boot`; DPM hardware line `{4,1,2,20}`; `daemon.cpp` gate reduced to `ro.aera.boot==1`.

**Deviation worth carrying forward — `Stop()`:** `Write(state,"stop")` is impossible on odin (`subsys8/state` is read-only; `/dev/subsys_modem` writes → EINVAL, §6.52/plan risk #2). The port uses `Write(kBootTrigger,"0")` best-effort and does **not** require an OFFLINE transition. Consequence: a follow-up `Connect` may find the modem still ONLINE and refuse until a recovery reboot. This is the *unverified stable shutdown interface* risk, now concrete.

**Unchanged honest verdict (plan §0/§9, §6.54, §6.55):** this fixes the *dial state machine* only. AERA performs no MBN/PDC carrier load, so the confirmed carrier wall (§6.55) is not addressed. The next step is packaging — `odin_pack.py` `Ramdisk.add()` → `/system/bin/aera-cellular-provider` + an rc → `out\skyward-odin.img` → flash `boot_b` → device test asserting `technology` 4G/5G vs `REGISTERED CDMA_1X_EVDO`.

## §6.57 — Path (C) step 2: the AERA provider is PACKED into `boot_b` — `out\skyward-odin-aera.img`, verified, repo untouched (2026-12-18)

**`E:\MiMoProject\mix4-twrp\out\skyward-odin-aera.img`** — 201,326,592 B (= the partition size), AVB footer magic `AVBf` present and internally consistent (image_size == image_offset == 98,426,880; `AVB0` vbmeta at the offset, 512 B; rollback_index 0). Kernel 51,464,704 B, ramdisk 46,954,623 B. Independently re-verified by hand, not just by the pack subagent.

**Three integration facts that were missing from the plan and are now established:**
- **The Skyward recovery already has its own cellular path** — `devices/odin/odin.toml` `[modules].load` already carries `rmnet_ctl/rmnet_core/rmnet_shs/rmnet_offload`, and the `[modem]` section carries `reprobe = ["4080000.qcom,mss", "soc:qcom,ipa_fws"]` **and `auto_dial = "ctnet"`**. So the AERA provider is a *replacement* for Skyward's built-in ctnet dial, not an addition — plan risk #4 is concrete: two dial paths would race for the QMI ports and the `rmnet` interface.
- **The device config lands in the ramdisk as `skyward/device.toml`** (from `--config`), *not* under `system/etc`. So disabling the built-in dial is a `--config` override on a working copy, not a repo edit.
- **The provider's CLI**: no args = daemon Unix-socket server (`daemon.cpp` `Main()`, argc==1); `--probe`; `connect <apn> <sub>` (sub `0`–`2`, driven over the socket); `disconnect`; `--nr-report`. So packaging needs only the binary plus a launcher — **no init rc** is required, since AERA's own rc/service concept is superseded by the socket-driven model.

**What the image carries** (ramdisk, decoded and checked):
- `system/bin/aera-cellular-provider` — mode `0o100755`, uid/gid 0, 8,460,528 B, SHA256 `b7a9f448e89ac69f3723705971c039d9d2b30644b430c635535bf0ab0d8d6330` == the built binary.
- `system/bin/aera-cellular-launch.sh` — `0o100755`, exactly `#!/system/bin/sh` + `exec /system/bin/aera-cellular-provider`.
- `skyward/device.toml` — **`auto_dial = ""`** (was `ctnet`), so the AERA provider owns the dial; `[modules].load`'s rmnet list intact.
- `system/bin/recovery` — unchanged (11,250,368 B, SHA256 == the built Skyward binary).

**Deliberately non-invasive:** the repo `F:\DevCache\skyward_new\skyward` was **not** modified — all new files are under `E:\MiMoProject\mix4-twrp\` (`odin_aera.toml`, `pack_aera.py`, `pack_aera.log`, `verify_pack_aera.py`, `verify_aera.py`, `out\skyward-odin-aera.img`). Pre/post `git status --porcelain` byte-identical (the repo was already dirty from earlier Skyward cellular work — not caused by this). All 43,603 repo file mtimes/lengths unchanged. The good pre-existing `F:\...\out\skyward-odin.img` (201,326,592 B, 2026-12-17) was **not** overwritten — the new image has its own name.

**Pack mechanics:** `pack_aera.py` is a copy of the repo `odin_pack.py` with exactly two extra lines after the `MTP_RC` add (`rd.add` for the provider and the launcher) — `main()` was not reimplemented by hand. `odin_aera.toml` is a copy of repo `odin.toml` whose only diff is that one `auto_dial` line.

**Carried-forward note for the test:** `Stop()` cannot reach OFFLINE on odin (§6.56), so a failed/retried Connect may find the modem still ONLINE. After flashing, if a dial attempt does not start cleanly, a recovery reboot is the honest reset — do not treat a refusal as a new failure mode.

**Verdict unchanged:** packaging does not touch the carrier wall (§6.55). The device test asserts `technology` 4G/5G vs `REGISTERED CDMA_1X_EVDO`.

## §6.58 — Project documentation consolidated + source synced to GitHub fork (2026-12-18)

Documentation pass and version-control sync (three parallel subagents, T1.2/T1.3/T1.4 done):

- **Consolidated handover doc (authoritative single source of truth):** `E:\MiMoProject\mix4-twrp\HANDOFF_MIX4_CELLULAR.md` (206 lines, 10 sections) — project & goal, honest verdict (carrier wall), path C completed (AERA static ELF + packed `skyward-odin-aera.img`), key measured elements (kernel `5.4.259-g8cc268997371`, `subsys8`, `/vendor/firmware_mnt/image`, `boot_adsp/boot`, IPA endpoint 1 / pipes 2/20 → `{4,1,2,20}`, rmnet modules, per-boot QMI port set), blocker list, next steps, artifact/path inventory, red lines, toolchain recipe, doc index. Every number sourced; unknowns marked 未验证.
- **Existing docs aligned to the 2026-12-18 state** (no forbidden file touched): `PROJECT.md` (new `## 0. 当前状态`), `FEATURES.md` (baseline `v0.5.2` → `v0.6.1` fixed; new cellular section), `CELLULAR_PROGRESS_REPORT.md` (new `## 0. 增补` above the untouched 2026-12-15 body), `HANDOFF.md` (points to the consolidated doc + running log), `SYNC.md` (sync/version state).
- **Source synced to GitHub:** the skyward repo `F:\DevCache\skyward_new\skyward` committed and **pushed to `fork/main`** (`Ruomengsiming/skyward-odin`): `7b6e556` → `10ec197`, with `ba2c689` (source: `cellular.rs` +467, `main.rs` +204, `iface.rs` +57, `skyward-config` +6, `odin.toml` +4) and `10ec197` (docs: `CELLULAR_HANDOFF.md` §6.56–§6.57, +1171). Verified: `git ls-remote fork main` == local HEAD `10ec197…`; `main...fork/main` in sync. Pushed over HTTPS; SSH to github.com is blocked from this host (redirected to 198.18.0.12, a NAT/rewrite address) — HTTPS is the only working path. Repo git identity is not configured globally; commits use `-c user.name="Skyward Odin" -c user.email="odin@local"`.
- **Not pushed (deliberate):** the untracked `docs/*.py`/`*.db`/`*.txt` analysis scratch (repo `docs/` convention tracks only `.md`+2 `.txt`); the `E:\MiMoProject\mix4-twrp\` working area (not a git repo); the 5 AERA upstream clones under `aera_src\` (third-party, must not be re-pushed); `out\skyward-odin-aera.img` (gitignored `*.img`).


## 6.59 — Two-version AI prompt completed + working area cleaned + handover packaged (2026-12-18)

Prompt rework into two versions, then scratch-area cleanup and handover packaging (two parallel subagents, T42/T43 done):

- **Version A — complete/advanced (with cellular), in place:** E:\MiMoProject\mix4-twrp\ADAPT_PROMPT.md, 385 -> **409 lines** (net +24). Cellular content added across 7 places: probe script block (probe\13-cellular-getprop.txt .. 17-cellular-lsmod.txt), decision-table row (subsys8 + rmnet_ctl => copy odin rmnet + auto_dial), new section **G. 蜂窝网络** in 第五节 (G1 rmnet modules + IPA endpoints, no ipanetm; G2 auto_dial + ramdisk skyward/device.toml; G3 AERA provider as optional replacement, static ELF + 5 CLI forms + launcher only; G4 dial state machine endpoint=1/pipes=2/20 -> DPM{4,1,2,20}, full qrtr_lookup scan, 1-byte pad; G5 honest carrier wall), 阶段 4 联调 step, 第七节 设计约定, 第八节 参考文件地图, 第九节 验收清单 (cellular item marked optional / expected-limited). The wall is stated honestly in four places: AERA fixes the dial state machine only and does not load carrier MBN/PDC, so it cannot be promised to break the SEARCHING CDMA_1X_EVDO wall.
- **Version B — fork adaptation only, new file:** E:\MiMoProject\mix4-twrp\ADAPT_PROMPT_FORK_ODIN.md, **333 lines**, 13 sections. Scope narrowed to basic + MIX4-specific on the fork upstream source: HIDL decrypt (odin is QGKI 5.4, pre-KeyMint), Magisk double-link root, recovery-as-boot double slot, haptics/charging. **Explicitly excludes** cellular / KernelSU / deep Wi-Fi / self-update, declared at lines 3-4 and pointing to Version A. All odin.toml fields verified against F:\DevCache\skyward_new\skyward\devices\odin\odin.toml; findings worth noting: RPMB paths are the concrete /dev/0:0:0:49456 / 49476 / 49488 + /dev/ufs-bsg0 (not the wildcard), RECOVERY_PATCH = "2099-12-31" at main.rs:1382, haptics.rs:211 lift_driver writes gain=0x80 / max=0x31, magisk.rs:455 seed_magisk_db from magisk.db.template.
- **Working area cleaned:** E:\MiMoProject\mix4-twrp\ went from **~500 entries to 39**. Deleted 464 temporary investigation artifacts (~150 .sh, ~120 .py excluding pack helpers, ~20 .c, ~20 extensionless compiled test binaries, ~20 .ko, ~80 .log, ~120 .txt spec/scan outputs, plus era-dodge/uild_smoke/dtb_work/handoff_extract/ipa_kmods/kheaders/
r_camp/	ools dirs and kheaders.tar.xz). Two dirs needed db kill-server + read-only attribute clear before removal (era-dodge .git pack, 	ools\adb.exe). Kept 38 deliverables: docs, out\skyward-odin-aera.img, mobile_data_odin\, era_src\, libs\, skyward-odin-src\, pack scripts, magisk/slot archives, .mimocode\.
- **Handover packaged:** E:\MiMoProject\mix4-twrp\mix4-cellular-handover_20261218.zip, **52 entries / 96.2 MB**, 	estzip OK. Layout handover/{docs,image,provider,pack,logs,root}/. Large source trees (era_src\ 175 MB, skyward-odin-src\ 81.7 MB, libs\ 10.2 MB, magisk_from_device\ 40.6 MB) stay on disk as working trees and are documented in the file map rather than duplicated into the archive. Boot image and provider verified intact after cleanup (192 MiB / 8,460,528 B).
- **Not pushed:** the prompt rework and this packaging are workspace-only; nothing was committed to the skyward repo this round, and the earlier ork/main push (10ec197) predates the prompt rewrite, so docs/ADAPT_PROMPT.md inside the repo (if any copy exists there) is now out of date relative to these two workspace versions.

## §6.60 — Six code-side gaps closed, five field names corrected against the IDL, image repacked (2026-12-18)

Code pass only: **no device touched, no flash, no commit**. Repo `I:\MiMo\mix4-twrp\skyward-odin` at `ea40062` + working-tree changes; `out\skyward-odin-aera.img` rebuilt and verified. Only `crates/skyward/src/cellular.rs` and `crates/skyward/src/main.rs` changed (`qmi.rs`, `iface.rs` untouched).

### A. Authoritative IDL check — five field names in this log were wrong

`qmiidl\qmi-service-nas.json`, `qmiidl\qmi-service-wds.json` and `qmiidl\qmi-enums-nas.h` (libqmi) were read against the observations. The wall is unchanged; the vocabulary is not.

| Claim in this log | IDL truth |
|---|---|
| `NAS 0x24` TLV 0x01 byte1 = `true_service`, byte2 = preferred data path | byte1 = **CS Attach State**, byte2 = **PS Attach State** (`QmiNasAttachState`: 0 UNKNOWN / 1 ATTACHED / 2 DETACHED); then Selected Network (`QmiNasNetworkType`: 1 3GPP2 / 2 3GPP); then Radio Interfaces behind a u8 count (`QmiNasRadioInterface`: 0x08 LTE, 0x0C 5GNR) |
| `NAS 0x4d` TLV 0x14 = "lte attach bit" (§6.50/§6.53) | **LTE Service Status** = `[Service Status][True Service Status][Preferred Data Path]` — no attach bit in it |
| `NAS 0x4d` TLV 0x19 first byte = packet-domain state | **LTE System Info** = `[Domain Valid][Domain][Service Capability Valid][Service Capability]…`; the domain byte is `QmiNasNetworkServiceDomain` (2 PS / 3 CS_PS) |
| `WDS 0x00a2` TLV 0x11 = "data service" | `Bind Mux Data Port`: TLV 0x10 = `{Endpoint Type, Interface Number}`, TLV 0x11 = **Mux ID** |
| `WDS 0x004d` = SetDataFormat, `NAS 0x33` = SetPreferredRatMode, `WDS 0x20` TLV 0x11 = call reason | `Set IP Family`; `Set System Selection Preference`; output TLV 0x10 = **Call End Reason (u16)**, 0x11 = **Verbose Call End Reason** (type + signed reason) |

Two log statements are therefore retracted:

- **§6.52 (`CELLULAR_HANDOFF.md:2082`) "the PS-attach criterion has never been met in any capture, system or recovery" is wrong.** The system frame `01 02 01 02 01 08` decodes as REGISTERED / CS=DETACHED / **PS=ATTACHED** / 3GPP / LTE — a working LTE-data phone, and the reason §6.52's "the target RAT is 5G NR_SA, we have been reading the wrong field" reframe was itself built on the misalignment.
- **§6.53's "each TLV is `type(1)+len(1)+value+pad(1)`" is wrong.** QMI replies carry **no** inter-TLV pad; that note mistook intra-TLV field widths for padding. `skyward-net/src/qmi.rs::tlvs()` (1-byte type + 2-byte LE length) is correct and was not changed.

What survives: the recovery frame `02 02 02 00 01 00` = SEARCHING / CS=DETACHED / **PS=DETACHED** / UNKNOWN / radio NONE. The recovery does not attach at all — not even CS — so "PS never attaches in recovery" stands, now grounded on byte2==2 instead of the misnamed `true_service`. Note that the "CS registers CDMA_1X_EVDO" line repeated in §6.43/§6.46/§6.53/§6.54 was this same misread: byte1=2 is CS=DETACHED, not a RAT name.

### B. The six changes

| # | Where | Change |
|---|---|---|
| 1 | `cellular.rs:519` | `dial()` no longer loads `ipanetm` (odin has none). The list is now the set `devices/odin/odin.toml` loads: `rmnet_ctl, rmnet_core, rmnet_offload, rmnet_shs`. Still non-fatal per module. |
| 2 | `cellular.rs:46`, `cellular.rs:636` | One constant `MUX_ID = 1`. `data_path()` sent 4, the captured bring-up's last step sent 1. **1 is kept**: it is the mux the system's own capture binds for this link, and 4 is the other mux the RIL opens (the trace shows 4/3/2 across clients). The `PROVISION_SPEC` literal still spells its value, so its comment says the two change together. |
| 3 | `cellular.rs:583` | `create_interface()` brings the parent `rmnet_ipa*` UP (`iface::set_up`) before `create_rmnet_link`. A failure is logged and the create attempted anyway (its own error is the honest one). No `iface.rs` change was needed. |
| 4 | `cellular.rs:550`, `cellular.rs:972` | A refused `WDS 0x0020` now parses and prints both end-reason TLVs (`0x10` u16, `0x11` verbose pair) to kmsg **and** into the returned error; the absence of both is named too — which is what this device actually returns (§6.46/§6.47). |
| 5 | `cellular.rs:375`, `:419`, `:461`, `:1084` | The attach criterion moved to the packet domain. `registration()` decodes all five serving-system fields (`reg/cs/ps/network/radio`); new `attach()` gates on **PS Attach State == 1** plus `NAS 0x4d` TLV 0x19's domain being PS/CS_PS (TLV 0x14 is reported, not gated — it has no attach bit). The old CS view is kept as reference output. `connect()` polls `wait_attached` (15 s) after `wait_registered` and, as before, still dials on a miss so the refusal stays visible. |
| 6 | `cellular.rs:940`, `cellular.rs:911`; `main.rs:158`, `:162`, `:1974` | Three probe steps exposed as optional CLI, **off** the dial path: `--probe usim` (UIM 0x0038 `0102000001100e00010ca0000000871002ff86ff0389`), `--probe rat` (NAS 0x0033 `1d0800ffffffef00000000`), `--probe plmn` (NAS 0x0044 `010400cc010b001001000115010008`). Plus a read-only `--attach` printing the gated fields (`reg/cs/ps/network/radio` + `ps/domain/lte/hdr`). `--regstate` keeps its shape and gains the new fields. |

```
recovery cellular --attach
recovery cellular --regstate
recovery cellular --probe usim|rat|plmn
```

### C. Build, pack, verify

- `cargo ndk -t arm64-v8a -P 30 build --release -p skyward` → ok in 1m00s (incremental); 1 warning, the pre-existing `unused_assignments` at `cellular.rs:346`. Binary **11,252,224 B**, sha256 `390d984b514c6c7531e2aaaf52e0af5371523f20606245e2047aed103cd13ba2`.
- `python pack_aera.py … --partition boot --out out\skyward-odin-aera.img` → **201,326,592 B** (kernel 51,464,704 / ramdisk 46,959,950, +5,327 B over §6.57), AVB footer consistent (`image_size == vbmeta_offset == 98,430,976`), 939 ramdisk entries.
- `python verify_aera.py` → **RESULT: ALL CHECKS PASSED** — 18 checks, incl. `recovery == built Skyward binary` (ramdisk sha == source sha), the AERA provider sha, `auto_dial = ""`, and the rmnet module load list.

### D. Found, deliberately not changed

- **`iface::create_rmnet_link()` hardcodes `IFLA_RMNET_MUX_ID = 0xbc00_0071`** (+ `0xffff_ffff`). That is not a mux id, and it cannot match `MUX_ID = 1` on the modem side: once attach works, the rmnet link and the WDS bind must name the **same** mux. Left alone — picking the value needs a device test.
- The pre-existing `unused_assignments` warning in `wait_registered()`.
- The three probe SETs remain accepted-but-ineffective (§6.46/§6.47/§6.53); nothing here claims otherwise, and none of them is in the dial path.
