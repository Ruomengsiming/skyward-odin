# MIX 4（odin / SM8350）蜂窝：可移植、可复现路径方案

> 2026-12-27。目标：**不依赖任何自研内核模块 / 外部 provider**，从仓库 + 手机自带分区就能复现蜂窝。
>
> **✅ 已成默认（2026-12-29）**：本方案的「持 fd 启动 modem」成为 Rust 路径的唯一启动方式
> （`main.rs` 已删掉 `finit_module` 循环，`build.py` 不再默认打包 `.ko`），拨号层的墙也已拆除——
> 对齐 AERA 的拨号序列后 **A5 真机 5/5 验收**（多轮，含无 `.ko` 镜像）。现状与路线见
> `docs/CELLULAR_ROUTE.md` §2.5/§2.6。以下为当时的论证与证据，保留作原理参考。

## 1. 结论

**modem 启动不需要自研内核模块。** 纯用户态 `open("/dev/subsys_modem")` + 持住 fd 即可，
真机已验证（见 §3）。~~当前剩下的唯一墙是**拨号层**（PS attach）。~~ **拨号层已于 2026-12-28 打通（A5）。**

## 2. 原理（内核源码 + 实测）

`/dev/subsys_modem` 的 fops **只有 `.open` / `.release`**（`msm_subsystem_restart.c`），
没有 ioctl / write / read。所以：

| 操作 | 内核行为 |
|---|---|
| `open("/dev/subsys_modem")` | `subsystem_get_with_fwname("modem","modem")` ← 启动触发 |
| 保持 fd 不关 | 引用计数 > 0，modem 保持 ONLINE |
| `close(fd)` | `subsystem_put()`，refcnt→0 时 `subsys_stop()` 拆除 |

这跟 `modem_loader.ko` 调的**是同一个函数** —— 模块只是把这件事用内核模块重做了一遍。

## 3. 真机证据（2026-12-27）

### 3.1 stock Android：`pm-service` 就是这么干的

- `init.target.rc:403` → `service vendor.per_mgr /vendor/bin/pm-service`
- `/proc/1375/fd/9 -> /dev/subsys_modem`（pm-service 持有）
- `/proc/modules` 里**没有**任何 modem 模块

### 3.2 recovery（可移植镜像，已刷 `boot_b`）

镜像 `out/skyward-odin-portable.img`（provider=none、无 `modem_loader.ko`），配置改动见 §5。
启动后：

```
=== modules ===                 # /proc/modules
rmnet_offload / rmnet_shs / rmnet_core / rmnet_ctl      ← 没有 modem_loader
=== subsys fd holders ===
/proc/445/fd/4 -> /dev/subsys_modem                    ← 445 就是 recovery 自己
```

dmesg：

```
[11.663] subsys-pil-tz 4080000.qcom,mss: modem: Brought out of reset
[11.663] subsys_powerup(): pil_boot is successful from modem
[11.740] skyward: holding the modem subsystem open        ← main.rs:1059 的 kmsg
[11.746] qrtr: Modem QMI Readiness RX cmd:0x2 node[0x0]
[11.747] sysmon-qmi: ssctl_new_server: Connection established
[11.748] rmt_storage:INFO: ... Open Request ... /boot/modem_fs1
[12.152] Sending QMI_IPA_INIT_MODEM_DRIVER_REQ_V01
```

`rmnet_ipa0` 出现（IPA 起来了）。

## 4. 现状：哪一步成立、哪一步没有

| 层 | 状态 | 说明 |
|---|---|---|
| IPA 固件 | ✅ | 写 `/dev/ipa` 一次（`main.rs:977-1005`） |
| **modem 启动** | ✅ **本次真机验证** | `open("/dev/subsys_modem")` + 持 fd（`main.rs:1006-1063`） |
| helpers | ✅ | `rmt_storage` + `tftp_server`（`helpers = true`） |
| **拨号** | ❌ | `recovery cellular --apn ctnet` → `QMI_ERR_70`（0x46），PS attach 墙 |

拨号实测输出：

```
cellular: data path endpoint 1
cellular: the modem refused the data path: QMI_ERR_3
Error: the modem refused the data call: no call-end reason (TLV 0x10 or 0x11): QMI_ERR_70
```

## 5. 最小改动清单

`devices/odin/odin.toml`：

```toml
[modem]
reprobe = ["soc:qcom,ipa_fws", "4080000.qcom,mss"]   # 加回 modem 子系统
helpers = true                                        # 已有
# 去掉 AERA 的 [[service]] path = "/system/bin/aera-cellular-launch.sh"
# 去掉后 provider 不再拥有 modem；可选设 auto_dial 走 CLI 拨号
```

代码**不用改** —— `main.rs:1006-1063` 已经实现了「放 modem 固件 → `open(O_RDWR)` → `mem::forget`」。

## 6. 剩余工作：把 AERA provider 的 dial 逻辑并进 `cellular.rs`

自带 `cellular.rs` 卡在 `QMI_ERR_70`（PS attach）；AERA provider（`mobile_data_odin/session.cpp`）
的 dial 已跑通。**根因已定位**：`cellular.rs` 的 `dial()`（C:534-577）是当年 CDMA 实验留下的
NON_PDP 拨号，**完全不发 APN**（`_apn` 参数未用，TLV 只有 0x16/0x19/0x35/0x39/0x3d/0x3e）；
provider 的 `StartNetworkInterface` 第一件事就是 `Tlv(0x14, apn)`（session.cpp:1088）。

### 移植清单（按优先级）

**P0 — 最可能直接解掉 `QMI_ERR_70`**

1. **`dial()` 带上 APN**（C:534-577）
   - 去掉 CDMA 的 `0x16/0x35/0x39/0x3d/0x3e` 组合，改为 `0x14 = apn bytes` + `0x19 = 4`
   - 对应 `session.cpp:1088`
2. **新增 APN 解析 `resolve_apn()`**（cellular.rs 现在完全没有）
   - WDS `0x2c` GetDefaultSettings（TLV `0x01`，先不带再 0/1/2）→ 出 TLV `0x14`
   - 回落：`0x2a` GetProfileList（TLV `0x10 {type}`，type=1,0）→ `0x2b` GetProfileContents（TLV `0x01 {type,index}`）
   - 过滤 `IMS/MMS/XCAP/SOS`（session.cpp:960-968）；剥 `@` realm、字符集/长度校验（972-1005）
   - `connect()` 在 apn 为空时先解析（这样配置里不必硬编码运营商）
3. **mode cycle**（provider 首连的 "免费 nudge"，session.cpp:837-875）
   - `0x2e` mode1（低功耗）→ 1s → `0x2e` mode0 → 再轮询注册
   - provider 里由 `/tmp/aera-cellular/register-mode-cycle` 开关控制；移植时**直接做成默认**

**P1 — 注册/会话判定对齐**

4. 注册轮询 2 轮 ×15s，轮间重发 `0x45`；`reg==3` 直接判失败（session.cpp:786-836）
5. `bind_subscription()` 用 `sub-1`；补 `0xaf` SetPreferredDataSubscription + `0xb0` Get 校验（session.cpp:430-446）
6. 新增 `lte_service_available()`：`0x4d` + `0x34` 确认（session.cpp:395-429）
7. `dial()` 之后加 `0x22` GetCurrentStatus，TLV `0x01` 必须 == 2（session.cpp:1096）
8. `address()` 从 `0x002D` GetCurrentSettings 换成 `0x2d` GetIPConfiguration（TLV `0x10 = {0x2310}`），
   读 `0x1e/0x20/0x21` 地址/网关/掩码、`0x15/0x16` DNS、`0x29` MTU（session.cpp:1100-1111）

**P2 — 数据通路与可靠性**

9. 路由 metric `601` → `30000`（session.cpp:1130）
10. IPA ioctl：`op6`(聚合 0x1e) / `op7`(格式 0x3e,16384,32) / `op5`(注册 netdev) on `rmnet_ipa0`；
    `EINVAL` 且 op6/op7 视为"已编程"（session.cpp:1122-1128）
11. 重试循环 `5→60s×2` + SSR 检测（daemon.cpp:64-111、session.cpp:1144-1150）
12. SIM：`0x2f`/`0x47` 查询 + `0x38` 一次性激活；PIN 用 `0x26`（现在是 DMS `0x0031` + UIM `0x0011`）
13. `Stop()`：`0x21` StopNetworkInterface（TLV 1 {handle}）

> 行号说明：`C:` = `crates/skyward/src/cellular.rs`，其余为 `mobile_data_odin/session.cpp`。
> P0 的三项是"最小可验证集"——先做 1+2+3，再上真机看 `QMI_ERR_70` 是否消失。

## 7. 风险与回滚

- **回滚镜像**：`backups/<serial>/boot_b.img`（sha256 `f695fec8…`，201,326,592 B）
- 可移植镜像 sha256：`d3d53769…`
- 只刷 `boot_b`，未碰 vendor_boot / system。
- 开机后 modem 在线期间注意 `restart_level`（RELATED 防整机复位）。
