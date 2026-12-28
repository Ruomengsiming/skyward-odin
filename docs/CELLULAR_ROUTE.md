# 蜂窝数据：原理性路线（唯一权威）

> 本文整合 `CELLULAR.md`（权威验收/路线）、`CELLULAR_HISTORY.md`（原始实验日志）、
> `CELLULAR_PORTABLE.md`（可移植 modem 启动）、`CELLULAR_PROGRESS_REPORT.md`（历史断点）、
> `ADAPT_PROMPT*.md`、`FEATURES.md`、`qrtr_servers_recovery.txt`、`replay_spec_v2.txt`。
> 只保留**必要的原理、路线与结果**；其余为冗余，不再重复。
>
> 目标：Skyward recovery **自己**把蜂窝数据拨起来（不依赖 AERA provider 守护进程），
> 效果等价于已端到端验证过的 AERA provider（`mobile_data_odin/`，5/5 ICMP）。
>
> 设备：Xiaomi MIX 4（odin / SM8350），serial `<serial>`，recovery-as-boot，A/B，只写 `boot_b`。

---

## 0. 三条判据（先读，贯穿全文）

1. **计数不等于通**。只认 `rmnet_aera`/`rmnet_skyward` 的 `rx_bytes`/`rx_packets` 增长 **加上** 真实流量（`toybox ping`）。`rmnet_ipa0.tx_dropped >= tx_packets` 在健康时也成立，不是故障判据。
2. **"registered" ≠ "attached"**。PS 附着判据是 `NAS 0x24` TLV 0x01 的 **byte2 == 1**，且 `NAS 0x4d` TLV 0x19 的 domain ∈ {2 PS, 3 CS_PS}。byte1 是 CS 附着，不是 RAT。
3. **`subsys8 = OFFLINING` 在冷启动时是正确的**（modem 只在首次 dial 时才拉起）。

---

## 1. 原理性路线（冷启动 → 可用数据）

每一层「谁写、什么机制、为什么」。**每个对象只有一个写入者。**

| # | 步骤 | 机制 / 为什么 |
|---|---|---|
| 1 | 基线 | `subsys8/state` = `OFFLINING` 是设计使然。只读。 |
| 2 | **IPA 固件** | 把 7 个文件 `ipa_fws.{mdt,elf,b00..b04}` 从 `/vendor/firmware` 拷到 `/etc/firmware`。**必须在 `mount_system_slotselect()` 之后**——init 把 modem 分区 bind 到 `/vendor/firmware`，遮住 vendor erofs 副本，早拷会 `ENOENT`。 |
| 3 | **IPA 上电（只写一次）** | `write("/dev/ipa","1")` → 驱动 `subsystem_get("ipa_fws")` → PIL boot。成功标志：`subsys0/state=ONLINE`、出现 `rmnet_ipa0`、dmesg `IPA FW loaded successfully` / `IPA driver is now in ready state`。**IPA 必须先于 modem 上电**，否则 modem ONLINE 后约 7s `enl2_dl` 崩。 |
| 4 | **helpers** | 起 `/vendor/bin/rmt_storage` + `/vendor/bin/tftp_server`（`LD_LIBRARY_PATH=/vendor/lib64:/system/lib64`，句柄 `mem::forget`）；挂 persist ext4 → `MS_BIND` 到 `/mnt/vendor/persist`。**没有这两个，modem 拿不到 EFS，QMI 服务永不注册**（实测 20s 无服务 vs 1.4s 全起）。 |
| 5 | **modem 启动** | 纯用户态 `open("/dev/subsys_modem", O_RDWR)` 并**持住 fd**（`mem::forget`）→ refcnt>0 → `subsys8` ONLINE。内核 fops 只有 `.open/.release`，**没有** ioctl/write/read；写任何值都 `EINVAL`。等价于 `modem_loader.ko`，但无需自研模块——**2026-12-29 已端到端验证（A5 5/5×2，见 §2.5）**。 |
| 6 | **rmnet 模块** | `rmnet_ctl`/`rmnet_core`/`rmnet_offload`/`rmnet_shs`（odin **没有 ipanetm**），须在 IPA 重探测前加载。 |
| 7 | **QMI/QRTR 发现** | `AF_QIPCRTR`（Android bionic = **42**）socket。先 NAS(3)，再同 node 的 WDS(1)/DMS(2)/UIM(11)/WDA(26)/DPM(47)。**端口每靴漂移，必须运行时查**：向 node0/port `0xfffffffe` 发 20 字节 `type=10 NEW_LOOKUP`，收 `type ∈ {3,4}` 的 SERVER 广播。 |
| 8 | **SIM/UIM** | `UIM 0x2f` 状态、`0x47` 身份、**至多一次** `0x38` 激活 USIM、PIN 用 `0x26`（不重发）。 |
| 9 | **绑订阅** | `WDS 0xaf`（u32 sub）→ `WDS 0xb0` 读回（TLV 0x10 必须等于请求）→ `NAS 0x45`（u8 = sub−1）。绑定是**按客户端**的。 |
| 10 | **注册轮询** | `NAS 0x24` 20×750ms × 2 轮，轮间重绑。**`QMI error 74` 不是失败**。 |
| 11 | **一次性 IPA 硬件数据口** | 每靴一次：IPA ioctl **op 3**（endpoint）+ **op 0x10**（pipes）→ 实测 **1 / 2 / 20**；`DPM 0x20` TLV 0x11 = `{1,4,1,2,20}`；`WDA 0x20` QMAP 协商。**不要每次拨号重发**。 |
| 12 | **绑数据路径** | `WDS 0x00a2`（TLV 0x10 = `{4,<endpoint>}`，TLV 0x11 = **mux 1**）→ `WDS 0x004d`（IPv4）。 |
| 13 | **拨号** | `WDS 0x20`（TLV 0x14 = APN 字节，TLV 0x19 = 4）→ 响应带 **session handle（TLV 1）**。APN 为空时才解析：`WDS 0x2c` ×4 → `0x2a`/`0x2b`；剥 `@realm`；跳过 `IMS/MMS/XCAP/SOS`。 |
| 14 | **等会话连上** | `WDS 0x22` 轮询，TLV 0x01 **== 2** 才继续。**这是 p10/p11 卡住的地方**。 |
| 15 | **建 rmnet 子链接** | `RTM_NEWLINK` kind=`rmnet`，parent `rmnet_ipa0`，mux **1**（u16），`IFLA_RMNET_FLAGS` = `0xbc000071`/`0xffffffff`（8 字节）。**`IFLA_LINKINFO` 必须是 18，不是 2**（见 §3）。父链建前 down、建后 up。 |
| 16 | **IPA 数据通道** | ioctl `0x89fd` on `rmnet_ipa0`：**op 6** `{6,0x1e,0,0,0,0}`、**op 7** `{7,0x3e,16384,32,0,0}`、**op 5** `{5,1,"<ifname>"}`（mux→netdev 注册）。op 6/7 的 `EINVAL(22)` 是「已编程」，**不是故障**。 |
| 17 | **地址/路由/DNS** | `WDS 0x2d`（mask **0x2310**）：0x1e 地址 / 0x20 网关 / 0x21 掩码 / 0x15,0x16 DNS / 0x29 MTU → 配地址、`route add default via <gw> dev <if> metric 30000`、`up`。DNS 写 `/skyward/run/cellular-dns`（不覆盖 WLAN 的），且**仅当 `/sys/class/net/wlan0/carrier != "1"`** 时才改 `/etc/resolv.conf`。 |

第二拨同一靴：跳过第 5–11 步（modem 是 boot-long 事实），直接走数据路径。

---

## 2. 结果与现状

### 2.1 已被真机端到端验证的（AERA provider，2026-12-19 验收）
IPA 自动上电、provider 自动启动、空 APN 解析为 `ctnet`、`rmnet_aera` 拿到地址/网关、
**真实 ICMP 5/5**（`rx_bytes` 0→420）、关→开约 1s、WiFi 优先/回落、`wlan0` 有 carrier 时不被抢解析器。

### 2.2 Skyward 自身 dial 的进度（本仓库 `crates/skyward/src/cellular.rs`）

| 里程碑 | 状态 |
|---|---|
| IPA 固件 + `rmnet_ipa0` | ✅ |
| modem 启动（`/dev/subsys_modem` 持 fd，**无 `.ko`**） | ✅（2026-12-29 A5 复验；`.ko` 仅 provider 构建打包） |
| helpers（rmt_storage/tftp_server/persist） | ✅ |
| QRTR/QMI 服务注册 | ✅（`dms/nas/uim/wds` 均应答） |
| SIM Ready + CS 注册 + PS ATTACHED（`radio=5GNR`） | ✅ |
| `WDS 0x00a2` / `0x004d` / `0x0020` | ✅（handle 如 `0x68d28500`） |
| rmnet 子链接创建 | ✅（`rmnet_aera`，IFLA_LINKINFO 18） |
| **数据会话 connected（`WDS 0x22`==2）** | ✅ |
| **地址/路由/DNS** | ✅（metric 30000、MTU 1500、双 DNS） |
| **真实上下行流量（net_verify）** | ✅ **sent=5 received=5 loss=0%** |

### 2.3 DL=0 根因与修复（2026-12-28 已验证）

**两个问题叠加导致 DL=0：**

1. **provision 重放的 NAS 消息干扰 modem 数据通路**
   - 原 `PROVISION_SPEC` 是 RIL 抓包序列，含 NAS 0x006c（大载荷 SET）、0x0002/0x0070/0x0003/0x0075/0x00cc 等 AERA 不发的消息
   - 这些消息把 modem 的数据通路状态改成了 AERA 不产生的形态
   - **修复**：替换为 AERA 最小 UIM 序列 `0 UIM 0047` + `300 UIM 002f`（SimIdentities + GetSimCards），足以让 QMI 服务注册
   - 完全去掉 provision → QMI 服务不注册（wds/dms/nas/uim/wda/dpm 全 false）

2. **reprobe 列表缺少 `4080000.qcom,mss`**
   - modem 启动代码在 `main.rs` 的 `else if device == "4080000.qcom,mss"` 分支里
   - 从 reprobe 移除后该分支永不执行 → modem 不启动 → QMI 服务不注册
   - **修复**：`odin.toml` reprobe 恢复为 `["soc:qcom,ipa_fws", "4080000.qcom,mss"]`

**验证结果**：

| 指标 | 修复前 | 修复后 |
|---|---|---|
| net_verify | sent=5, received=0 | **sent=5, received=5** |
| rxPackets | 0 | **12（持续增长）** |
| rxBytes | 0 | **992** |
| loss | 100% | **0%** |

### 2.3 关键根因（本轮新发现，docs 里没有）

**`crates/skyward-net/src/iface.rs` 的 `IFLA_LINKINFO` 曾被写成 `2`，正确值是 `18`。**
`2` 是 `IFLA_BROADCAST`（`NLA_BINARY, len=32`），内核把整个 LINKINFO 载荷当广播地址量长度：
- flags 8 字节 → 载荷 40 > 32 → `-ERANGE(-34)`
- flags 4 字节/无 → 载荷 ≤32 → 过长度校验但 kind 不可见 → `-EOPNOTSUPP(-95)`

这**完全解释**了历史上一律 `-34/-95`、父链 up/down 都救不回来的现象。改为 `18` 后内核才读到
`kind=rmnet` 并调用 `rmnet_newlink`（p9/p11 的 ack 显示属性类型变成 `0x8012`，`rmnet_skyward` 建成）。

### 2.4 p 系列镜像（刷在 `boot_b`）

| 镜像 | 改动 | 结果 |
|---|---|---|
| p8 | 建链前父链 down、建后 up | 仍 `-34/-95`（父链假设证伪） |
| p9 | **`IFLA_LINKINFO` 2→18** | `rmnet_skyward` 建成 ✅ |
| p10 | 建链后 `WDS 0x22` 轮询 + `0x2d` mask `0x2310` | `0x22` 20s 内不 connected |
| p11 | 加诊断（打 `0x00a2/0x4d/0x20` 响应、`0x22` 状态） | 三个 QMI 全成功，会话仍不连 |
| p12 | 建链后加 **IPA op 6/7/5** | 已测：`0x00a2/0x4d/0x20` 全 SUCCESS，会话仍不连 |
| p13 | 同上 + APN 解析 / mode cycle / 更多日志 | 已测：`0x20` SUCCESS（handle `0x90efc1e4`），`0x22` 仍不 connected |

### 2.5 当前状态（2026-12-28 晚，本仓库最终镜像复验）

**已达成（A5 复验通过）**：纯 Rust 拨号在 `skyward-odin-rust-final.img`（无 provider）上
`net_verify` **三轮全部 `sent=5 received=5 loss=0%`、`available:true`**，每轮 `rx +5 pkts / +420 B`
（恰为 5 个 ICMP 应答 × 84 B），`tx_dropped=0`，`wlan0` 全程 down，默认路由唯一在 `rmnet_aera`。

**本轮定稿的改动**（相对 12-28 上午通过点 `68eadd1`/`36ad995`）：

1. **绑定拆分**：`bind_subscription`（WDS 0xaf/0xb0 **+ NAS 0x45**）只在 bring-up / 注册等待前发；
   每次 `dial()` 只发 `bind_data_subscription`（WDS 半边）。AERA 注释明说 NAS 0x45 不随数据开重复发
   （`session.cpp:435-437`）——拨号时重发会把已建立的注册打掉（实测 dial+2s 跌 SEARCHING）。
2. `set_online` 用 AERA 的 4 字节载荷 `Tlv(0x01,{0})`（`session.cpp:731,754`）。
3. `attach()` 判据对齐 AERA（`registered && ps==1 && domain_ok`），LTE TLV 只作诊断不作门禁。
4. 注册等待改为两轮 15s + 轮间重绑（`session.cpp:793-836`），绑定提前到等待之前。
5. **拨号路径去掉三件 AERA 不做的事**：`WDS 0x25` 统计查询、`GRO_HW` ethtool、IPv6 配置——
   分别改在 `SKYWARD_STATS`/`SKYWARD_GRO` 环境变量后面（默认关）。
6. `SKYWARD_CELLULAR_HOLD=<secs>`：拨号后保持 QMI 客户端并每 2s 打 `HOLD poll` 日志（取证用）。

**验收协议（2026-12-28 修正，必须遵守）**：

- **跑任何网络验证前先 `ifconfig wlan0 down`**，且验证循环里每轮复查（auto-join 会把 wlan0 拉起来）；
  默认路由必须在 `rmnet_aera`（`WRONG-IFACE` 即判无效）——否则 WiFi 抢路造成假阳性。
- **运营商网关不回 ICMP echo**（实测 35/35 FAIL，provider 路线同样 FAIL）：
  网关 ping 只记录**不作门禁**；判据 = 公网 `223.5.5.5` ping 通 + `rmnet_aera` rx 增长 + wlan0 保持 down。
- **先证明 bearer 活再跑 `net_verify`**：注册窗口与 bearer 存活是两个独立的随机条件；
  配方 = `prove_then_verify.sh`（HOLD=120 拨号 + ping 循环，首个 `PUBLIC OK` 打印 READY）→
  READY 后**立刻** `net_verify`。窗口外/ bearer 死后补跑必然 100% loss。

**已知偏差（如实记录）**：

- `cellular --regstate` 在数据实际通流时仍可能显示 `SEARCHING registered=no`——
  NAS serving-system 显示与 bearer 存活不同步，**通流以 net_verify/计数为准，不以 regstate 为准**。
- 注册窗口长短随机（实测 2s~38s）；窗口过后 `radio=NONE` 不自恢复（同靴第二拨偶发可再通）。
- `rmnet_ipa0.tx_dropped` 非 0（IPA 父链有丢弃计数）是常态；判据只看业务接口 `rmnet_aera` 的 `tx_dropped==0`。
- 路由 metric 显示 29999（ioctl `rt_metric` 语义比 `ip route` 少 1），纯外观，对齐 AERA 时传 30000。

**Git 分支**：`main` = `fork/main`（纯 Rust 拨号 + provider 源码同仓；`cellular/rust-dial` 已并入）。

**已验证（2026-12-29）：Rust 路径默认不再打包、也不需要 `modem_loader.ko`。**
`main.rs` 的 reprobe 分支现在**只**持 `/dev/subsys_modem` 的 fd（`mem::forget`）拉起 MSS；
`build.py` 仅在显式设置 `SKYWARD_ODIN_MODEM_LOADER` 时才打包 `.ko`——那是 **provider 构建**
的事（`session.cpp:531` 的 `Module()` 自己加载它），纯 Rust 构建与 CI 均不设该变量。

验证记录（镜像 `skyward-odin-rust-noloader.img`，sha `C00BAF44…`，与现默认构建等价）：
kmsg 只有 `holding the modem subsystem open`（无任何 modem_loader 行），QMI 四服务 0.7s 注册，
subsys8 持续 ONLINE 200s+ 不掉，自动拨号 14.4s 发起、132.5s 拨通，
`net_verify` 两次 **5/5**。`.ko`（v1.1，源码已丢）自此降级为 provider 专属组件；
打包脚本 `out/pack-rust-noloader.sh` 可复现该镜像，`out/pack-rust-provider.sh` 已显式带上 `.ko`。

**待办**：
1. T15.3-15.7 交付链
2. 注册窗口 2s 死亡的根因（拨号后 NAS 跌 SEARCHING 不自恢复）——不影响 A5，但影响无人值守稳定性

### 2.6 最新路线（2026-12-29）

**已完成（本里程碑全部验收过真机）**：

| 项 | 证据 |
|---|---|
| A5 真实流量 | 纯 Rust 拨号 `net_verify` **5/5 ×3**（baf01d1），OFF/ON 循环后再 **5/5 ×2**（aa14137），无 `.ko` 镜像 **5/5 ×2**（本节） |
| 拨号对齐 AERA | 绑定拆分（NAS 0x45 仅 bring-up）、`set_online` 4 字节、注册两轮重绑、去掉 0x25/GRO/IPv6（baf01d1） |
| 移动数据 UI | 无 provider 时页面/首页行/开关全通：`cellular-link` 状态回退、后台 `place_call`+永久 hold、OFF 取消/ON 验活重拨、拨号中显示启动中（aa14137） |
| 状态栏图标 | hold 线程每 30s NAS 0x4f 采样 → `bars/dbm/rat` → 四格扇+数据箭头（aa14137） |
| 自动拨号时序 | 开机 ~14s 发起（修复 arrive 门禁 + `StartNetwork` 45s 超时 + stub launcher，aa14137） |
| modem 启动 | 持 fd 路径端到端 A5（本节）；`.ko` 路径为历史默认，同样验证过 |
| provider 路线 | 同设备 A/B 实测 5/5（12-29），注册稳定保持，作为对照组 |

**验收协议（必须遵守，见 §2.5）**：先关 WiFi（每轮复查）→ 判据 = 公网 ping + `rmnet_aera` rx 增长
（运营商网关不回 ICMP，网关 ping 不作门禁）→ 先用 `prove_then_verify` 确认 bearer 活再跑 `net_verify`。

**剩余工作（按优先级）**：
1. **注册 2s 死亡根因**——拨号后 NAS 常在 2s~38s 内跌 SEARCHING 且不自恢复（流量可继续通，
   以流量为准）；影响无人驻留场景的稳定性与状态栏信号显示的真实性
2. **T15.3-15.7 交付链**（见原待办）
3. **隐藏 WiFi 贴脸定案**——扫描/定向探测/驻留时间均已排查正常，5 个已存 AP 全不在射频范围；
   拿到 AP 旁定案，若边缘灵敏度不足再做 ini 加长 active 驻留的 A/B
4. 上游 `origin/main` 落后约 10+ 提交，找窗口合并（安全分支 `pre-upstream-merge` 仍在）

---

## 3. 必要的参考（只留会用到的）

**QMI 报文 id**：NAS 0x24/0x4d/0x45/0x33/0x44；WDS 0x00a2、0x004d、0x0020、0x002c、0x002a、0x002b、
0x002d、0x0022、0x00af、0x00b0；DPM 0x20（TLV 0x11）；WDA 0x20；UIM 0x2f/0x47/0x38/0x26。

**TLV 关键值**：`0x00a2` → 0x10 `{4,<endpoint>}`、0x11 = mux 1；`0x0020` → 0x14 APN、0x19 = 4；
`0x002d` → mask 0x2310，读 0x1e/0x20/0x21/0x15/0x16/0x29。

**报文框**：`type(1) + len(2, LE) + value`；**TLV 之间不加填充**；TLV 0x02 = `{u16 result, u16 error}`。

**IPA ioctl**：`0x89fd`，作用于 `rmnet_ipa0`，6 个 u32 字；op 3/0x10 查询、op 5/6/7 编程；
op 6/7 的 `EINVAL(22)` 视为已编程。

**常量**：`MUX_ID = 1`、`SUBSCRIPTION = 1`、`IFLA_LINKINFO = 18`、
`IFLA_RMNET_FLAGS = 0xbc000071/0xffffffff`、路由 metric `30000`（CLI 旧值 601）。

**文件/开关**：`/tmp/aera-cellular/status.json`（provider 真相）、`/skyward/run/{wlan-dns,cellular-dns}`。

**红线（仍然有效）**：R1 不写两次 `/dev/ipa`；R2 不写 `subsysN/state`；R3 不写 `boot_adsp/ssr`；
R4 不 unbind/bind `subsys-pil-tz`；R5 不 `rmmod/insmod`；R8 不硬编码 APN；R9 不加 `ipacm`；
R11 op 6/7 `EINVAL` 不致命；R14 只刷 `boot_b`、只 `fastboot reboot recovery`；
R15 设备上只有 `ifconfig`/`toybox ping`，**没有** `ip`/`route`/`ping`；R17 不硬编码 QMI 端口。

**构建/刷写**（`workdir=<repo root>`）：
```
$env:ANDROID_NDK_HOME='<NDK>'
cargo ndk -t arm64-v8a --platform 30 build --locked --release -p skyward
$env:SKYWARD_ODIN_STOCK='<stock-boot-odin.img>'
$env:SKYWARD_ODIN_OUT='<out>/skyward-odin-pN.img'
$env:SKYWARD_ODIN_QEMU='<qemu-aarch64-static>'
& $env:MIMO_PYTHON devices\odin\pack\build.py
```
纯 Rust 构建**不需要**任何 modem_loader 环境变量——镜像里没有 `.ko`，modem 由
`/dev/subsys_modem` 持 fd 拉起（§1 第 5 步、§2.5）。只有 provider 构建才多设两个变量：
`SKYWARD_ODIN_PROVIDER=<provider 二进制>` 与
`SKYWARD_ODIN_MODEM_LOADER=<devices/odin/modem_loader.ko>`（provider 自己加载它）。
CI 走同一条 `build.py` 路径、不设这两个变量，产出即纯 Rust 无 `.ko` 镜像。

刷写走 `android-debug-mcp`：`device_reboot(bootloader)` → `fastboot_flash(boot,b,backup=boot_b.img)` →
`fastboot_reboot(recovery)`。备份 `backups/<serial>/boot_b.img`
（sha256 `f695fec8…`）。`/tmp` 是 tmpfs，每次重启清空，探针要重推。

---

## 4. 下一步（历史文本，已被 §2.5 取代——保留仅作 p 系列排查的参照）

> **本节写于「0x22 永不 connected」时期，问题已在后续 p 系列与 12-28 定稿中解决**
> （A5 见 §2.5）。以下现象与待测清单**不再是当前状态**，不要据此行动。

**现象（当时）**：`0x00a2`/`0x004d`/`0x0020` 全部 QMI SUCCESS（拿到 session handle），
`rmnet_skyward` 建成，但 `WDS 0x22` 的 TLV 0x01 在 60s 内始终 ≠ 2，故 `0x2d` 无设置。

**待测（p12）**：第 16 步的 IPA op 6/7/5 是否让会话连上。若无变化，按序排查：
1. `WDS 0x20` 的 APN 形式：provider 用 TLV 0x14（本实现一致）；系统成功那笔（Dial B）**不带 APN**（`16010000 19010004 35010001 39010001 3d010001 3e08…`）。两种都试。
2. `WDS 0x22` 的 TLV 0x01 实际值（0=inactive/1=connecting/2=connected/3=disconnecting）——已加诊断打印。
3. mux 是否必须与 `0x00a2` 的 TLV 0x11 一致（本实现两边都是 1）。
4. PS 附着判据是否真满足（`NAS 0x24` byte2==1 且 `NAS 0x4d` domain∈{2,3}）——`0x46` 通常意味着 PS 未附着。

**验收**：`rmnet_skyward` 有地址/网关、`rx_bytes` 随真实 `toybox ping 223.5.5.5` 增长、
`ifconfig` 显示 `UP RUNNING`。

---

## 5. 已判定为冗余/过时（不要再据此行动）

- `CELLULAR_PROGRESS_REPORT.md`：2026-12-15 断点，「PS 附着=唯一卡点」已被后续证伪，作历史留档。
- `ADAPT_PROMPT.md` §G5「PS 永不着附的硬墙」：过时；§G1 的 `reprobe` 若加 `4080000.qcom,mss` 会让
  Skyward 与 provider 抢 modem，**保持 `odin.toml` 只有 `soc:qcom,ipa_fws`**。
- `WLAN_FORK_NOTES.md`：纯 WLAN/PR，唯一有用一句「`[wlan] firmware` 与 `ipa_fws.*` 同在
  `/etc/firmware`，缺 `qca6490/amss.bin` 会内核 panic」。
- `ADAPT_PROMPT_FORK_ODIN.md`：自述「❌ 蜂窝网络」，只留 v0.6.1 基线与路径。
- `replay_spec_v2.txt`：是**超集轨迹**不是最小 bring-up；含 `DMS 0x2e` 会崩 modem
  （`EX:kernel:0x0:enl2_dl:0x15c`），去全部 `DMS 0x2e` 后能跑；无端口列；约 4h40m 实时。
  只作数据参考，不当脚本跑。
- `qrtr_servers_recovery.txt`：健康启动的服务表基线，**端口不可当值用**（每靴漂移）。
