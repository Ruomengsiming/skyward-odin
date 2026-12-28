# CELLULAR — odin（小米 MIX 4 / SM8350）蜂窝数据规格（交付版）

> **文档性质**：可交付、可验收、可现场恢复的**流程规格**，不是实验记录。
> 读者不需要读过任何对话历史即可据此安装、操作、验证与恢复。
>
> **代码为准**：本规格以**源码**为最终权威。凡历史记录（`docs/CELLULAR_HISTORY.md`，即原
> `CELLULAR_HANDOFF.md` 的 2257 行运行日志）与源码不一致处，一律以源码为准，并在
> §1.4 逐条列出裁定结果。凡无法引用源码、日志原文或验收证据的断言，标记为
> **未验证 / unverified**，并写明"用什么测量可以定论"。
>
> **证据引用格式**：`文件:行号`（源码）、`§6.xx`（历史记录中的小节号）、`T<n>`（该会话的
> 子任务记录 `…/memory/sessions/ses_ffe5d767686e8ffeOP0trAxBjy/tasks/T<n>/progress.md`）、
> `MEMORY.md:行`（`…/memory/projects/global/MEMORY.md`）。
>
> **时间基线**：源码树 `skyward-odin`（HEAD `ea40062` + 工作区改动）、provider 源码
> `mobile_data_odin/`（生产二进制 `aera-cellular-provider.apn7`）、验收基线 2026-12-19。

> **订正（2026-12-28 核对，源码 `53881ed`）**：本文多处（§3 对象表、S6、§1.4 第 7 条、§9 D1）
> 描述 modem 的拉起方式。**以当前仓库代码为准**：
>
> - provider 在 `providers/aera/session.cpp:531` 调 `Module("modem_loader")`，落到
>   `runtime.cpp:291-298` 的 `finit_module`，这是**主路径**；模块加载失败才回退到
>   `session.cpp:534` 写 `/sys/kernel/boot_adsp/boot`。
> - 该处注释（`session.cpp:525-528`）写明：odin 的 boot trigger 节点**只拉 ADSP**（它本来
>   就在 ONLINE），MSS 的 PIL 启动必须由 `modem_loader.ko` 完成——它在 workqueue 上调
>   `subsystem_get_with_fwname("modem","modem")`。
> - 仓库里有**两个** `.ko`：`devices/odin/modem_loader.ko`（**7,592 B，v1.1**，NDK clang +
>   kheaders 编译，带 `__cfi_check` stub、workqueue 调用、vermagic 精确匹配
>   `5.4.259-qgki-…`）与 `providers/modem_loader/modem_loader.simple.ko`
>   （5,000 B，14 行源码 + `mkko.py` 产物，CRC `0x1E5B7AB7` 与内核不符、无 CFI stub）。
>   源码见 `providers/modem_loader/{modem_loader.c,mkko.py,README.md}`；**v1.1 的源码已丢失**，
>   逻辑由 strings 逆推（README 有记录）。AERA provider 源码已 vendor 进 `providers/aera/`。
> - **打包归属（2026-12-29 起）**：`build.py` **仅在显式设置 `SKYWARD_ODIN_MODEM_LOADER` 时**
>   打包 `.ko`——那是 provider 构建（provider 的 `Module()` 自己加载它）；纯 Rust 构建与 CI
>   **不设该变量、镜像里没有 `.ko`**，modem 由 `main.rs` 持 `/dev/subsys_modem` fd 拉起，
>   已端到端 A5 验证（`CELLULAR_ROUTE.md` §2.5/§2.6）。历史上「默认打包 7,592 B v1.1」
>   的说法自该日起失效。
>
> **仍然未验证**：12-19/12-20 的 A1–A8 验收跑的是当时的 `aera-cellular-provider.apn7`，而本
> 工作区 12-18 那个二进制里 `modem_loader` 字符串为 0 次、只有 `boot_adsp/boot`——两者不是
> 同一份产物，当时靠什么把 modem 拉到 ONLINE 离线无法定论。定论需真机取
> `dmesg | grep -i pil`、`subsys8/state`、`lsmod | grep modem_loader`。

---

## 0. 阅读约定

| 记号 | 含义 |
|---|---|
| **前置** | 执行该步之前必须成立的事实；不成立则先做该步的"失败分支" |
| **动作** | 原样可执行的命令或文件操作（命令、标识符、路径、日志原文保持原样） |
| **期望** | 判定成功的**唯一**依据：sysfs 值、dmesg/kmsg 原文、`provider.log` 原文，或真实流量 |
| **超时** | 该步最长允许耗时；超过即进入失败分支 |
| **失败分支** | 抛出的异常文案 + 它落到哪里（`status.json` / `provider.log` / 页面） |
| **现场恢复** | 不改镜像、不刷机即可回到可用状态的动作；超出范围者指向 §7 禁止清单 |
| **未验证** | 没有源码/日志/验收证据支撑的断言；同时给出定论所需的测量 |

**三条判定纪律**（贯穿全文）：

1. **计数器不能单独判活。** `rmnet_ipa0` 是辅助网卡，可用时它自己的 `tx_dropped` 也会 ≥ `tx_packets`
   （实测 11 vs 16，`MEMORY.md:160`）。判死活只看业务接口 `rmnet_aera` 的 `rx_bytes`/`rx_packets`
   增长，并且**必须同时有真实流量**（ICMP 或 DNS）。
2. **"已注册"不是"已附着"。** 数据呼叫的门是**分组域附着**：`NAS 0x24` TLV 0x01 的 **byte2
   (PS Attach State) == 1**，且 `NAS 0x4d` TLV 0x19 的 domain ∈ {2 PS, 3 CS_PS}
   （`cellular.rs:438-477`）。byte1 是 **CS Attach**，不是 RAT 名（§1.4 第 5 条）。
3. **开机 `subsys8` 读 `OFFLINING` 是正确状态**，不是故障：provider 在**首次 connect** 时才加载
   `modem_loader.ko` 拉起 modem（`odin.toml:180-196`、`session.cpp:507-513`、`MEMORY.md:171`）。

---

## 1. 范围与非目标

### 1.1 本规格覆盖什么

在 **Skyward recovery（`boot_b`，recovery-as-boot）** 内，由两个程序协作把蜂窝数据从冷启动做到
可用，并在 WiFi 同时存在时保持互不破坏：

| 程序 | 位置 | 角色 |
|---|---|---|
| Skyward 本体（Rust） | `/system/bin/recovery` | 开机时放置并上电 **IPA 固件**、启动 modem 用户态助手、启动 provider 服务；页面与 socket 客户端 |
| `aera-cellular-provider`（静态 C++） | `/system/bin/aera-cellular-provider`，由 `/system/bin/aera-cellular-launch.sh` 启动 | **拥有 modem、QMI、数据呼叫、`rmnet_aera`、`/etc/resolv.conf`** |

覆盖：IPA 固件放置与单次上电、provider 自动启动、modem PIL 上电、QMI 服务发现、UIM/SIM、
订阅绑定、注册等待、数据通路（DPM/WDA）、每呼叫数据路径（WDS 0x00a2/0x004d）、APN 解析（含空 APN）、
拨号、地址与路由、resolver、关闭/重开、WiFi 共存与故障切换。

### 1.2 非目标（本设计**不**做，也不承诺）

| 非目标 | 说明 / 证据 |
|---|---|
| 不停机、不刷机、不碰分区 | 本规格全部动作都在 recovery 运行时内存里（`/tmp`、`/etc/firmware` 为 rootfs ramdisk）。刷机、改槽位、写 `vendor_boot` 一律不在范围内（`MEMORY.md:145`、§7） |
| 不提供 **modem 停止**接口 | odin 上无法从用户态停 modem：`subsys8/state` 是 `0444`、`/dev/subsys_modem` 写 `1`/`start`/`boot`/`modem` 全 `EINVAL`（§6.30 原文）。所以"关移动数据"只拆数据呼叫（`session.cpp:538-558`） |
| 不解 PUK、不解锁被 blocked 的卡 | 代码只识别 `puk_required`/`blocked` 并如实上报（`sim.hpp:71-79`、`session.cpp:67-71`），不做 PUK 流程 |
| 不加载载波 MBN / 不激活 PDC 档案 | 数据呼叫**不需要**它们：AERA 的参考实现同样不做 MBN/PDC 加载（§6.44），provider 也不做（`session.cpp` 无 PDC 客户端）。MCFG/PDC 的尝试全部为负结果（§6.20o/§6.37/§6.48/§6.50/§6.52/§6.55） |
| 不证明 5G 吞吐或 SA/NSA 模式 | `--nr-report` 自述"只测 NR 射频证据，不证明吞吐或 SA/NSA"（`daemon.cpp:87`） |
| 不接管 Android 系统的 RIL | 系统槽自己起 modem；recovery 与系统互不代管（§2、§6.29） |
| 不做短信/语音/eSIM 双卡 | `UIM 0x2f` 实测只有 1 张卡（§6.38） |
| 不保证其他机型 | 见 §9；参数见 §10，但 IPA endpoint、模块名、固件位置都是本机实测值 |
| 不在设备配置里硬编码运营商 APN | 这台 MIX 4 **不是运营商定制机**，只是插了中国电信卡（`MEMORY.md:172`）。空 APN 为默认（`ui.rs:1247`、`main.rs:154`） |
| 不用 `recovery cellular --apn` 与 provider 并拨 | 两者共用一套 QMI 服务；CLI 在 provider 在时**拒绝**拨号（`cellular.rs:1048-1060`） |

### 1.3 已交付能力与验收判据（八条）

判据一律是**真实流量或 sysfs/日志事实**，不接受"计数器看起来对"。

| # | 能力 | 怎么证明（验收动作 → 期望事实） |
|---|---|---|
| A1 | 开机**自动**放置 IPA 固件并上电，零人工 | `cat /sys/bus/msm_subsys/devices/subsys0/state` → `ONLINE`；`ls /sys/class/net` 含 `rmnet_ipa0`；`dmesg` 含 `IPA FW loaded successfully` |
| A2 | 开机**自动**启动 provider 守护进程 | `/dev/socket/aera-cellular` 存在；`cat /tmp/aera-cellular/status.json` 的 `pid` 在 `/proc` 里活着，且 `boot_id` 等于 `cat /proc/sys/kernel/random/boot_id` |
| A3 | **空 APN** 由 modem 自报解析 | `status.json` 的 `apn` 为空、`effective_apn` 非空、`apn_source` 为 `default settings`（或 `profile`）；`provider.log` 有 `layer 1: WDS 0x002c … APN verdict: valid`。实测解析为 `ctnet`（T43/T52） |
| A4 | 数据呼叫成立 | `status.json` `connected:true`、`state:"connected"`、有 `address`/`gateway`/`interface:"rmnet_aera"`；`provider.log` 有 `WDS returned a live data-session handle`、`WDS packet-service state is connected`、`Cellular connected; Wi-Fi remains preferred` |
| A5 | **真实双向流量** | `ifconfig wlan0 down` 后确认蜂窝是**唯一**默认路由，再 `toybox ping -c 5 223.5.5.5` → `5 packets transmitted, 5 received, 0% packet loss`，且 `rmnet_aera` 的 `rx_bytes` 从 0 增长（实测 0→420，T52） |
| A6 | **同一靴**内关→开 | `disconnect-async` → `state:"off"`、链路与默认路由消失、`subsys0`/`subsys8` 仍 `ONLINE` 且 `crash_count` 不变；再 `connect` → ~1 s 内 `connected:true`、ping 5/5；`provider.log` 出现 `Data-call-only fast path: this process already brought the modem up this boot`，且**没有** `Awaiting NAS registration (attempt 40/40): registration=2` |
| A7 | WiFi 优先、蜂窝兜底、WiFi 掉线**自动接管** | 双在线时 `/proc/net/route` 有两条默认：`wlan0` metric **0**、`rmnet_aera` metric **30000**；`ifconfig wlan0 down` 后蜂窝成为唯一默认且 ping 5/5（**不碰 provider**）；`ifconfig wlan0 up` 后 WiFi 路由自行恢复 |
| A8 | WiFi 载波在时 resolver **不被抢** | 一次 WiFi 关联全程采样 `cat /etc/resolv.conf` 与 `stat /etc/resolv.conf`：内容与 mtime 不变，`provider.log` **不出现** `Resolver /etc/resolv.conf taken over`；只有 `wlan0` 载波为 0 时出现 `taken over`，WiFi 回来立刻出现 `restored: wrote empty` |

> A1–A8 在 2026-12-19 的镜像级验收中全部 PASS（`MEMORY.md:171`）；A5/A6 的首次数据流与
> EINVAL 定性见 T52、T55，A7/A8 的代码级保证与修复见 T53、T58、T59。

### 1.4 与历史记录的冲突裁定（日志 vs 代码）

| # | 历史记录的说法 | 代码事实 | 采信 |
|---|---|---|---|
| 1 | §6.56/§6.57：`Stop()` 会 `Write(kBootTrigger,"0")`，因此重连可能因 modem 仍 `ONLINE` 被拒 | `Stop()` **刻意不碰** boot trigger，只做 WDS 0x21 + 恢复 resolver + `link del`，并记录 `Leaving the modem and IPA firmware ONLINE (data call only)`（`session.cpp:538-558`） | **代码** |
| 2 | §6.20x：recovery 内"拨号不可达"，`rmnet_data*` 永不出、无 IP | 该结论针对 **Skyward 自带 QMI 拨号路径**（`cellular.rs`）。交付路径是 provider：拨号成立、`rmnet_aera` 有地址、ICMP 5/5（T52/T55） | **代码 + 验收** |
| 3 | §6.44、`MEMORY.md:172`：APN 来自 `WDS 0x85` | provider **不发 0x85**（该 msgid 是 IDL 未定义的厂商扩展，在本机无应答，`session.cpp:918-922`）。顺序是 `WDS 0x2c`（默认设置）→ 失败再 `WDS 0x2a/0x2b`（profile 库）（`session.cpp:982-1047`） | **代码** |
| 4 | §6.35/§6.36：0x00a2 必须用 `ds=4`、拨号必须用"无 APN 的 Dial B" | provider 用 TLV 0x11 = **mux 1**（`session.cpp:896-904`），拨号**带**解析出的 APN（TLV 0x14，`session.cpp:1059`）。§6.36 已自证 ds=4/Dial B "no difference" | **代码** |
| 5 | §6.20b/§6.52：`true_service` 是 PS 附着字段；byte1=2 读作"CS 注册在 CDMA_1X_EVDO" | `NAS 0x24` TLV 0x01 = `[注册态][CS Attach][PS Attach][Selected Network][radio 数][radio…]`；byte1=2 是 **CS=DETACHED**（§6.60 已撤回旧说法，`cellular.rs:391-393`、`863-871`） | **代码（与 §6.60 一致）** |
| 6 | §6.53：QMI 回包每个 TLV 带 1 字节 inter-TLV pad | 解析为 `type(1)+len(2, LE)+value`，无 pad（`qmi.hpp:154-159`）。§6.60 已撤回 | **代码（与 §6.60 一致）** |
| 7 | §6.28/§6.31：modem 要 `DTB qcom,boot-enabled` 才能保住引用 | 交付路径用 provider `Module("modem_loader")` → `finit_module`（`session.cpp:531`），失败才回退写 `/sys/kernel/boot_adsp/boot`（`session.cpp:534`）；DTB 未改。`main.rs:1047-1063` 的 `/dev/subsys_modem` fd-hold 仍在，但 `odin.toml:186-196` 的 `reprobe` 只列 `soc:qcom,ipa_fws`，该分支对本机**不生效**（休眠代码） | **配置 + 代码** |
| 8 | T52：`/etc/resolv.conf` 的"resolver 一半 PASS" | 该 PASS 只说明文件为空；真正的缺陷是**每次 WiFi 关联都被写一次**（T53 的 CONFLICT ③），已修：`Dns()` 以 `WifiCarrierUp()` 为门（`session.cpp:193-201`、`runtime.cpp:423`） | **代码（T58 之后）** |
| 9 | `RULES_CATALOG` F11：生产写法应"仅 bit0"（deaggregation） | 代码默认 `IFLA_RMNET_FLAGS` = `0xbc000071/0xffffffff`（`runtime.hpp:142`），且本机内核头只定义 4 个位，该值在已定义位上等价于 bit0（`MEMORY.md:167`）。改为"仅 bit0"**未在本机验收** | **代码现状 + 标注未验证** |
| 10 | §6.20g：IPA 必须先于 modem 上电，否则 modem 约 7 s 后 `enl2_dl` 崩溃 | 一致：`main.rs:977-1005` 先放 IPA 并写 `/dev/ipa`，modem 由 provider 在首次 connect 时才拉起（`odin.toml:180-185`） | 两者一致 |

**未验证（定论方法见括号）**：mux id 取 1 是否对**其他** mux/载波同样正确（在真机上把 `MUX_ID`
改成 4 重跑 A4/A5，看 0x00a2 是否仍成功）；`rmnet-flags` 换成"仅 bit0"后下行是否仍通（同上 A5 判据）；
WDS 0x2d 回包里的 IPv6 字段（0x25/0x26/0x27）在本机从未观测到地址（开 IPv6 载波或用双栈 APN 复测
`Received IPv4 configuration` 之后的 `add_ipv6`）。

### 1.5 运营商名显示（UI 层）

移动数据页的「运营商」行按此优先级取名（`crates/skyward-ui/src/app/cellular.rs`
`carrier()`）：

1. **服务网络的 PLMN 查表**：`plmn`（如 `46011`）经 `fmt::carrier` 查本地化名称
   （本机 → 「中国电信」）。这是本机的实际显示路径。
2. **SIM 的 `EF_SPN`**：`status["spn"]` 非空时用之——SIM 自己写的那张卡的名字，
   漫游时仍说归属网。
3. **PLMN 数字本身**：两者都没有时兜底显示数字。

原因与事实：

- modem 的 `operator` 文本在本机**不是合法 UTF-8**（`-N�V5u�O` 一类 mojibake），
  provider 不读它（`cellular.rs` 字段注释 `plmn`/`spn`）。
- 本机 SIM 的 `EF_SPN` **读不出来**：UIM Read Transparent（`0x0020`）对
  `EF_SPN`（`0x6F46`）与 canary `EF_ICCID`（`0x2FE2`）一律回 **QMI error 48**
  （INVALID_ARGUMENT）。已排除文件不存在（会是卡结果码 `6A82`）、路径（`7F20` 与
  `7FFF` 都试过）、AID（清空与否错误码不变）、设备未就绪（那是 52）。定性：modem
  固件要求先 Change Provisioning Session（UIM `0x0038`，**SET**）才能读卡文件，
  而本规格**禁止新增 SET**（见 §1.2），故 EF_SPN 不作为交付能力，运营商名由
  PLMN 提供。SPN 读失败只记日志，不阻塞拨号（锦上添花，不能挡数据面）。
- `plmn` 与 `technology`（接入制式）在数据**关→开**后保留：它们描述的是当前
  服务小区，关掉数据呼叫不改变这件事（`ClearConnectionLocked` 不再清它们，
  见 §4/§6.9）；`bars`/`signal_dbm`/`signal_valid` 则是实时测量，不为保留值。

---

## 2. 所有权模型

**过去绝大多数混乱都来自这一节没有写死。** 下列每一条都是排他的：同一对象只有一个写者。

| 对象 | 唯一所有者 | 何时/如何取得 | 谁**不得**写 | 证据 |
|---|---|---|---|---|
| **modem（`subsys8` / MSS）** | `aera-cellular-provider`（首次 `connect` 时） | `Module("modem_loader")` → `finit_module`（`session.cpp:531`，主路径）；失败才回退 `Write("/sys/kernel/boot_adsp/boot","1")`（`session.cpp:534`），见文首订正 | Skyward 本体：`odin.toml:186-196` 的 `reprobe` **只**列 `soc:qcom,ipa_fws`；`recovery cellular` 在 provider 在时拒绝拨号（`cellular.rs:1048-1060`） | `session.cpp:464-517`、`odin.toml:180-196` |
| modem 的**所有权记录** | provider | 成功上电后写 `/tmp/aera-cellular/modem-owner` = 本靴 `boot_id`（`runtime.cpp:119-124`） | 任何其他进程 | `runtime.cpp:114-125`；门禁见 §4 |
| **IPA 固件（`ipa_fws` / subsys0）** | **Skyward 本体**，开机时 | 放 `/etc/firmware/ipa_fws.{mdt,elf,b00..b04}`，然后**单次**写 `/dev/ipa`（`main.rs:977-1005`） | provider、任何脚本 | `main.rs:963-1005`、`odin.toml:175-185` |
| **QMI 规则（谁发 QMI）** | provider（其 `ModemContext` 的 dms/nas/uim/wds/wda/dpm 客户端**进程级**长存） | 首次 connect 建客户端，之后永不在拆除时释放（`session.cpp:576-589`、`runtime.hpp:108-128`） | Skyward 的 `cellular.rs`（在 provider 在时拒绝）；任何 adb 侧 `qmi_seq`/`qmi_replay` 试验工具 | `session.cpp:587-617`、`cellular.rs:1048-1060` |
| **`rmnet_ipa0`** | **内核 IPA 驱动**（`/dev/ipa` 上电后自己创建） | 由 A1 决定 | 谁都不写；provider 只对它发 ioctl 与 `link set up`（`session.cpp:1085`） | `main.rs:998-1001` |
| **`rmnet_aera`（业务接口名）** | provider | `CreateLink()` RTM_NEWLINK，父接口 `rmnet_ipa0`、mux 1、`IFLA_RMNET_FLAGS` 取自 knob（`runtime.cpp:356-393`） | Skyward 的 CLI 拨号——它用**自己的**名字 `rmnet_skyward`，因为 `rmnet_aera` 属 provider（`cellular.rs:599-613`） | `runtime.hpp:57`、`cellular.rs:599-613`、T59 |
| **`/etc/resolv.conf`** | provider，**且仅在 `wlan0` 载波为 0 时**（`WifiCarrierUp()` 为真则立刻 `RestoreDns()` 返回） | `Dns()`（`session.cpp:193-237`） | `wlan.rs` 从不写它（只有 `/skyward/run/wlan-dns`）；CLI 路径只写 `/skyward/run/cellular-dns` | `session.cpp:193-259`、`runtime.cpp:423`、T53、T58 |
| **`/skyward/run/wlan-dns`** | Skyward `wlan.rs` | DHCP 租约落地时写，WiFi 掉线时删（`wlan.rs:1085-1095`、`:1213`） | provider | `wlan.rs`、T59 |
| **`/skyward/run/cellular-dns`** | Skyward `cellular.rs::address()`（**只在 CLI 拨号路径**） | CLI 拨号成功并配好地址后 | provider（不写） | `cellular.rs:708-719`。**注意**：交付配置下 provider 持有 modem，CLI 拨号被拒，因此该文件在交付态下**不会**被写；蜂窝 DNS 实际由 `/etc/resolv.conf` 生效（§8.2） |
| **`/sys/module/firmware_class/parameters/path`** | provider，**只在 modem 固件加载窗口内** | `PrepareFirmware()` 写 `/vendor/firmware_mnt/image`；modem 报 `ONLINE` 后立刻 `RestoreFirmwarePath()`（`session.cpp:146-180`、`:659-664`） | Skyward 本体（它改用 `/etc/firmware` 放置文件，不碰该 knob）；第三方在窗口内的写入会被保留不覆盖（`session.cpp:166-172`） | §8.4 |
| **`/etc/firmware/`** | Skyward 本体 | IPA 7 个文件、WLAN 固件、`modem*`（若启用 mss 分支）都放这里（`main.rs:982-997`、`wlan.rs:1348-1356`） | provider（它用 `/vendor/firmware_mnt/image` + knob） | `main.rs`、`wlan.rs:49` |
| **`/dev/socket/aera-cellular` 与 `/tmp/aera-cellular/`** | provider | daemon 启动时 bind、退出时 unlink（`daemon.cpp:143-146`、`:220`） | 除 §7 规定的换二进制流程外，谁都不删 | `client.hpp:15-18` |
| **`/tmp/aera-cellular-operation.lock`（存储租约）** | 备份/还原（`StorageLease`，`LOCK_EX`） | 取得前先发阻塞 `disconnect`（65 s）（`client.hpp:52-77`） | provider 只取 `LOCK_SH`（`session.cpp:459-463`） | 二者互斥：有存储操作时 `connect` 抛 `Finish the current storage operation first` |
| **`net.dns1` / `net.dns2` 属性** | provider（与 `resolv.conf` 同进同退，且只在自己写过时才还原）（`session.cpp:227-232`、`255-257`） | `Dns()`/`RestoreDns()` | 其他进程 | 同上 |

---

## 3. 启动序列规格

一次冷启动到数据可用的完整顺序。**S1–S5 由 Skyward 本体在开机时完成（零人工）**，S6–S17 由
provider 在**第一次 `connect`** 时完成。同一靴内第二次 `connect` 只走 S12–S17（快路径，见 §4）。

| 步 | 由谁 | 一句话 |
|---|---|---|
| S1 | — | 只读基线核对 |
| S2 | Skyward | 放置 IPA 固件到 `/etc/firmware` |
| S3 | Skyward | **单次**写 `/dev/ipa` |
| S4 | Skyward | 起 `rmt_storage` + `tftp_server` + bind persist |
| S5 | init → launcher | 启动 provider 守护进程 |
| S6 | provider | modem PIL 上电：`Module("modem_loader")` → `finit_module`（`session.cpp:531`，主路径），失败才回退写 `/sys/kernel/boot_adsp/boot`；见文首订正 |
| S7 | provider | QMI 服务发现 |
| S8 | provider | UIM / SIM（含 PIN） |
| S9 | provider | WDS/NAS 订阅绑定 |
| S10 | provider | 注册等待（含 LTE 兜底） |
| S11 | provider | 数据通路一次性配置（IPA query / DPM / WDA） |
| S12 | provider | 每呼叫数据路径 + APN 解析 + 拨号 |
| S13 | provider | 建 `rmnet_aera`、配地址 |
| S14 | provider | IPA 内核 ioctl（6/7/5） |
| S15 | provider | 地址与默认路由（metric 30000） |
| S16 | provider | resolver（仅 WiFi 载波不在时） |
| S17 | provider | connected 与稳态循环 |

### S1 只读基线核对

- **前置**：设备在 Skyward recovery（`adb shell id` → `uid=0(root)`）。
- **动作**（全部只读）：
  ```
  id
  cat /sys/bus/msm_subsys/devices/subsys8/state
  cat /sys/bus/msm_subsys/devices/subsys0/state
  ls /sys/class/net
  cat /sys/module/firmware_class/parameters/path
  cat /tmp/aera-cellular/status.json
  cat /proc/sys/kernel/random/boot_id
  ```
- **期望**：`uid=0(root)`；`subsys8` 为 `OFFLINING` 或 `OFFLINE`（首次 connect 之前，**这是正确状态**）；
  `subsys0` 为 `ONLINE` 且 `/sys/class/net` 含 `rmnet_ipa0`（A1 已成立）；firmware knob 为空；
  `status.json` 的 `boot_id` 等于本靴 `boot_id`、`pid` 在 `/proc` 下存在。
- **超时**：无。
- **失败分支**：`subsys0` 不是 `ONLINE` → A1 未成立，按 S2/S3 判读；`status.json` 缺失或 `boot_id`
  不符 → A2 未成立，按 S5 判读；`cat subsys8/state` 返回 `Permission denied` → **设备不在 recovery**，
  在系统模式（§7 症状 W0）。
- **现场恢复**：无（读不到状态本身就是待诊问题）。

### S2 放置 IPA 固件（Skyward，开机）

- **前置**：`mount_system_slotselect()` 已执行（`main.rs:957`）。此前 init 把 modem 分区 bind 在
  `/vendor/firmware`，**遮住**了 vendor erofs 自己的固件目录，`read /vendor/firmware/ipa_fws.mdt`
  会是 `ENOENT`（`main.rs:963-969`）。
- **动作**：`create_dir_all("/etc/firmware")`；对 `ipa_fws.mdt`、`ipa_fws.elf`、`ipa_fws.b00`…`b04`
  共 7 个名字，从 `/vendor/firmware/<name>` 读到内存再写到 `/etc/firmware/<name>`（`main.rs:977-997`）。
- **期望**：kmsg 7 行 `placed ipa_fws.<x> for the IPA firmware`；`/etc/firmware/ipa_fws.mdt` 存在
  （7020 B，§6.27 实测）。
- **超时**：无显式超时（7 次小文件读写）。
- **失败分支**：kmsg `did not place <name>: <err>`，继续下一个文件；7 个全失败则 S3 必失败。
- **现场恢复**：`mkdir -p /etc/firmware` 后 `cp /vendor/firmware/ipa_fws.* /etc/firmware/`，
  **仅在 `/dev/ipa` 从未被写过时**才能按 S3 手工触发；否则见 S3 的恢复。

### S3 单次 `/dev/ipa` 写（Skyward，开机）

- **前置**：`/etc/firmware/ipa_fws.mdt` 可读；`rmnet_ipa0` 尚不存在；**本靴 `/dev/ipa` 未被写过**。
- **动作**：`std::fs::write("/dev/ipa", "1")`（`main.rs:1002`）——与厂商 `/vendor/etc/init/ipa_fws.rc`
  的 `on early-boot` / `write /dev/ipa 1` 同一条路径：驱动写处理里 `subsystem_get("ipa_fws")` → PIL 启动
  （§6.20g 原文）。
- **期望**：kmsg `IPA firmware subsystem powered up`；约 1–5 s 内
  `cat /sys/bus/msm_subsys/devices/subsys0/state` → `ONLINE`，`ls /sys/class/net` 出现 `rmnet_ipa0`；
  `dmesg` 依次含 `ipa_fws: Brought out of reset`、`subsys_powerup(): pil_boot is successful from ipa_fws`、
  `IPA FW loaded successfully`、`IPA driver initialization was successful.`
- **超时**：~5 s（实测 1 s，T43/T52）。
- **失败分支**：kmsg `IPA firmware subsystem did not power up: <e>`；subsys0 停在 `OFFLINING`；
  `dmesg` 可见 `Direct firmware load for ipa_fws.mdt failed with error -2` → `Falling back to sysfs
  fallback for: ipa_fws.mdt`（**这两行是正常的首次尝试，不是失败**，§6.26/T24）→ 若 `/etc/firmware`
  里没有文件才 `ipa_fws: Failed to locate ipa_fws.mdt(rc:-2)` / `pil_boot failed`。
- **现场恢复**：**禁止再写第二次 `/dev/ipa`**——驱动状态机只消费第一次
  （`ipa_fw_load_sm_handle_event: ignore multiple requests to load FW`，§6.26 原文）。唯一恢复 =
  重启 recovery（`fastboot reboot recovery` 或页面「重启到 recovery」），让 Skyward 重跑 S2→S3。

### S4 启动 modem 用户态助手与 persist（Skyward，开机）

- **前置**：`[modem] helpers = true`（`odin.toml:188-191`）。
- **动作**（`main.rs:1298-1376`）：以 `LD_LIBRARY_PATH=/vendor/lib64:/system/lib64`、stdio 全 null 起
  `/vendor/bin/rmt_storage` 与 `/vendor/bin/tftp_server`，句柄故意不读（`std::mem::forget`）以活过
  recovery；再把 `/dev/block/by-name/persist`（ext4）挂到 `/skyward/persist`，并 `MS_BIND` 到
  `/mnt/vendor/persist`。
- **期望**：kmsg `/vendor/bin/rmt_storage pid=<n> is running`、`/vendor/bin/tftp_server pid=<n> is running`；
  persist 记 `persist already mounted` 或挂载成功；`ls /proc/*/comm` 能看到两个名字。
- **超时**：每个程序 1.2 s 后按进程名核对。
- **失败分支**：kmsg `could not start <program>: <e>`、`could not mount persist: <e>`、
  `could not bind persist: <e>`。
- **后果（必须理解）**：没有 `rmt_storage`，modem 拿不到 EFS，**QMI 服务永不注册**。§6.33（无助手 →
  `wds=false dms=false nas=false uim=false` 持续 20 s）与 §6.34（加上助手 →
  `modem services up after 1.4s`）是同一台机上的对照。
- **现场恢复**：
  ```
  LD_LIBRARY_PATH=/vendor/lib64:/system/lib64 /vendor/bin/rmt_storage &
  LD_LIBRARY_PATH=/vendor/lib64:/system/lib64 /vendor/bin/tftp_server &
  mkdir -p /skyward/persist /mnt/vendor/persist
  mount -t ext4 /dev/block/by-name/persist /skyward/persist
  mount --bind /skyward/persist /mnt/vendor/persist
  ```
  SELinux 为 permissive，`avc: denied … tclass=qipcrtr_socket permissive=1` 属正常放行（§6.34）。

### S5 provider 自动启动（init → launcher）

- **前置**：ramdisk 里有 `system/bin/aera-cellular-provider`（0755，root）、
  `system/bin/aera-cellular-launch.sh`（0755）、`system/bin/modem_loader.ko`（0644）——
  `odin_pack.py:54-56`、`:590-597`，`verify_aera.py:72-104` 校验。
- **动作**：`odin.toml:315-318` 的 `[[service]]` 起 launcher；launcher 内容固定为
  `#!/system/bin/sh` / `setprop ro.aera.boot 1` / `exec /system/bin/aera-cellular-provider`
  （`odin_pack.py:592-594`）。daemon 侧门禁：`ro.aera.boot` 必须等于 `1`，否则**直接 `return 1`，
  无任何日志**（`daemon.cpp:132-136`）。
- **期望**：`/dev/socket/aera-cellular` 存在（0600）；`/tmp/aera-cellular/status.json` 出现且
  `state:"off"`、`message:"Mobile data is off"`、`available:true`、`boot_id` = 本靴、`pid` 在 `/proc`。
- **超时**：服务排在其它服务之后（`odin.toml:305-314` 说明它写在最后）；页面 1 s 轮询一次
  （`ui.rs:1239` `CELL_EVERY`）。
- **失败分支**：无 socket 且无日志 → `ro.aera.boot` 不是 `1`；有日志 `No supported Qualcomm modem
  control was found` 或 `The kernel has no QRTR modem transport` → `status["available"]=false`，
  `state:"off"`、`message` 为这两句之一（`runtime.cpp:158-168`、`daemon.cpp:148-151`）。
- **现场恢复**：`setprop ro.aera.boot 1` 后手工 `sh /system/bin/aera-cellular-launch.sh &`。
  **换二进制**必须先按 §7 的"kill + 清 socket/锁 + setsid 启动"流程，否则会被 Skyward 以 ~1 Hz 重拉回旧二进制。

### S6 modem PIL 上电（provider，首次 connect）

- **前置**：收到 `connect`；modem 不是"别人启动的 ONLINE"——门禁
  `state=="ONLINE" && !ModemOwned()` → 拒绝（`session.cpp:475-476`）。
- **动作**（`session.cpp:464-517`）：`AcquireLease()`（`/tmp/aera-cellular-operation.lock` 上 `LOCK_SH`）
  → `Capability()` → 载入 `rmnet_ctl`/`rmnet_core`/`rmnet_offload`/`rmnet_shs`（已在则跳过）
  → `PrepareFirmware()`（校验 `/vendor/firmware_mnt/image/modem.mdt` 可读，写 firmware knob）
  → 等 QRTR 14/4096 → `LimitRestartLevel()`（subsys8 与 subsys0 的 `restart_level` 尽力降为 related）
  → `Module("modem_loader")` → 快照 `subsys8/crash_count`。
- **期望**：`provider.log` 依次出现
  `Loading the four RMNET modules (no network routes changed)`、
  `Selecting the mounted /vendor/firmware_mnt/image modem firmware`、
  `Firmware lookup path /sys/module/firmware_class/parameters/path set to /vendor/firmware_mnt/image (was …)`、
  `Waiting for vendor RMTFS (14) and TFTP (4096) QRTR services`、
  `QRTR RMTFS (14) and TFTP (4096) endpoints published`、
  `Loading modem_loader to start the MSS subsystem`。
- **超时**：QRTR 助手发现 10×200 ms = 2 s；PIL 等 `ONLINE` 80×250 ms = 20 s（`session.cpp:648-658`）。
- **失败分支**（原文即用户可见）：
  `Finish the current storage operation first`（存储租约被占）；
  `Vendor modem storage services are not ready`；
  `Missing or incompatible kernel module: <name>`；
  `Cannot configure the modem firmware lookup path`；
  `Modem startup timed out`；
  `MSS is in an unexpected state during startup: <state>`；
  `The modem is already running outside AERA mobile data; reboot recovery first`。
- **现场恢复**：助手缺失 → S4；`Modem startup timed out` → `dmesg | grep -i modem`（注意 grep 精确
  设备名 `4080000.qcom,mss`，`adsp` 的固件回退噪声会把 `tail` 刷掉，T6.5）；**禁止**
  unbind/bind `subsys-pil-tz`（§7）；唯一可靠复位 = 重启 recovery。

### S7 QMI 服务发现

- **动作**：`Discover()` 反复重扫（`session.cpp:670-698`）：先找 NAS（svc 3），再在**同一 node** 上找
  WDS(1)/DMS(2)/UIM(11)/WDA(26)/DPM(47)。
- **期望**：`Modem QMI services ready on attempt N/60 (M endpoints)`。
- **超时**：60 次 ×1 s = 60 s（MSS 固件加载完成后服务注册可能超过 12 s，故给足）。
- **失败分支**：每次失败记
  `Modem QMI discovery attempt N/60 failed: Required modem service <id> is unavailable (published QRTR endpoints: M)`；
  60 次后 `Modem QMI data services unavailable`。
- **判读**：`M=0` → QRTR 上根本没有应答（S4/S6 未成立）；`M>0` 但缺某个 id → 该服务未注册，多为
  EFS 未就绪（回 S4）。
- **现场恢复**：回 S4 手工起助手，然后 `disconnect-async` + 重新 `connect`。**端口每靴漂移，禁止硬编码**
  （§6.53 实测 NAS=57/WDS=61/UIM=60/DMS=68/WDA=63/DPM=59/MCFG=17）。

### S8 UIM / SIM（含 PIN）

- **动作**（`session.cpp:11-109`、`sim.hpp`）：`UIM 0x2f` 读卡状态、`UIM 0x47` 读身份（存 SHA-256，
  不落明文 ICCID）；无已分配应用时**至多一次** `UIM 0x38` 激活 USIM；`pin_required` 时把 PIN 交给
  `UIM 0x26`。
- **期望**：`UIM ready: logical subscription 1, physical SIM slot 1`；`status.json` `sim_state:"ready"`。
- **超时**：每 500 ms 轮询；`initializing` 计数上限 120（≈60 s）；PIN 提交 10 s。
- **失败分支**：`The selected data SIM has no provisioning application`、`SIM initialization timed out`、
  `Selected SIM is not present`、`Unsupported SIM slot`、`SIM changed before PIN verification`；
  PIN 结果写 `pin_result{request,id,outcome}`，`outcome ∈ {success, failed, unknown}`。
- **现场恢复**：拔插/换卡后重新 `connect`；PIN 场景走 §5 的 `verify-pin`；**超时也不重发 PIN**
  （`session.cpp:104-105`：即使传输超时也只查状态）。

### S9 订阅绑定（WDS + NAS）

- **动作**（`session.cpp:408-424`）：`WDS 0xaf`（u32 订阅号）→ `WDS 0xb0` 读回校验 → `NAS 0x45`（u8 = sub−1）。
- **期望**：`Binding WDS and NAS to selected subscription`；读回 TLV 0x10 == 请求值。
- **超时**：6 s。
- **失败分支**：`Invalid data subscription`、`The modem did not select the requested data SIM`。
- **现场恢复**：重新 `connect`（首连走完整 bring-up）。绑定**按客户端生效**：不能在一个进程里绑定、
  在另一个进程里查询（§2.3）。

### S10 注册等待（含 LTE 兜底）

- **动作**（`session.cpp:756-852`）：`NAS 0x24` 轮询，20×750 ms 一轮 ×2 轮，轮间重绑订阅；
  若 knob `/tmp/aera-cellular/register-mode-cycle` 内容为 `1`，再多一轮 DMS 模式 1→0 的实验（默认关闭）。
- **期望**：`NAS reports registered packet service`；否则 LTE 兜底链
  `Legacy NAS reports detached; checking current LTE service` →
  `LTE service check: available=… v2=… packet-domain=… packet-capability=… forbidden=… rejection-indicator=…` →
  `LTE service confirmed; configuring IPA data channel`。
- **超时**：2×15 s（实验轮再 15 s）。
- **失败分支**：`NAS explicitly reports registration denied`；
  `Carrier LTE service is unavailable or restricted`（此时代替它的是 `Network selection preference unavailable`，
  仅日志）。QMI error 74（`QMI_ERR_NOT_YET_AVAILABLE`）**不**算失败，只继续轮询（`session.cpp:778-782`）。
- **现场恢复**：回 S4/S6；同靴第二次 `connect` 走快路径、**不等待注册**（`session.cpp:594-609`）。

### S11 数据通路一次性配置（IPA query / DPM / WDA）

- **动作**（`session.cpp:853-889`）：确认 `rmnet_ipa0` 存在 → IPA ioctl op 3（endpoint）与 op 0x10（pipes）
  → `DPM 0x20`（svc 47，TLV 0x11 = `{1,4,<endpoint>,<pipes1>,<pipes2>}`）→ `WDA 0x20`（svc 26，QMAP 格式协商）。
- **期望**：`Querying IPA endpoint`、`IPA endpoint ready (measured 1/2/20)`、
  `Opening DPM hardware data port`、`DPM open-data-port succeeded`、
  `Negotiating WDA QMAP data format`、`WDA data-format negotiation succeeded`、
  `Persistent modem context ready; a later connect uses the data path only`。
- **超时**：每次 QMI 12 s。
- **失败分支**：`rmnet_ipa0 is absent after RMNET module loading`（A1 未成立）、
  `WDA returned an incompatible data format`。
- **现场恢复**：`rmnet_ipa0` 缺失 → 回 S2/S3（只能重启 recovery）。**DPM/WDA 只做一次**，per-call 不重发
  （`session.cpp:884-886`：Android 的 data-ON 也只重发 `WDS 0x00a2`）。

### S12 每呼叫数据路径 + APN 解析 + 拨号

- **动作**（`session.cpp:893-1070`）：`WDS 0xaf`/`0xb0` 重绑 → `WDS 0x00a2`（TLV 0x10 = `{4,<endpoint>}`，
  TLV 0x11 = **mux 1**）→ `WDS 0x004d`（IP family 4）→（APN 为空时）APN 解析 → `WDS 0x20`
  （TLV 0x14 = APN 字节，TLV 0x19 = 4）。
- **期望**：`Binding WDS to the selected subscription for this data call`、
  `Binding WDS to IPA data endpoint 1 and mux 1 for this data call`、`WDS endpoint binding succeeded`、
  `WDS IPv4 selection succeeded`、`Starting IPv4 data session`、`WDS returned a live data-session handle`。
- **APN 解析（仅当请求 APN 为空）**：先 `WDS 0x002c`（Get Default Settings）四次尝试——无 profile type，
  再 type 0/1/2；仍无有效值才查 profile 库 `WDS 0x2a`（type 1 后 type 0）与 `WDS 0x2b`。
  每个候选都先原样记一行
  `layer 1: WDS 0x002c without a profile type APN Name: <len> bytes, hex <hex>, text "<raw>", after @ strip "<name>"`
  再记 `… APN verdict: <verdict>`，verdict ∈
  `valid` / `empty` / `nothing before @` / `longer than 100 bytes` /
  `characters outside [A-Za-z0-9.-_]` / `dedicated IMS/MMS/XCAP/SOS profile`。
  `@` 之后是 modem 追加的 realm，先剥掉（`ctnet@mycdma.cn` → `ctnet`）；IMS/MMS/XCAP/SOS 专用 profile
  一律跳过——历史实测"连上但零下行"就是拨到了 IMS profile（T43 Phase A 原文：`effective_apn:"IMS"`）。
- **超时**：0x2c 5 s×4；0x2a/0x2b 各 5 s；`WDS 0x20` 45 s。
- **失败分支**：`WDS returned no data handle`、`WDS data session is not connected`、
  `WDS returned incomplete IPv4 parameters`、`Invalid cellular MTU`、
  `Enter the carrier APN in AERA mobile-data settings`。
- **现场恢复**：`Enter the carrier APN…` = 该卡没有可用互联网 APN，页面手填 APN 后重连；
  其余见 §7 判读表。

### S13 建链路并配地址

- **动作**（`session.cpp:1083-1088`、`runtime.cpp:342-393`）：`CreateLink()`（RTM_NEWLINK，父
  `rmnet_ipa0`，`IFLA_RMNET_FLAGS` 取自 `/tmp/aera-cellular/rmnet-flags`，默认
  `0xbc000071/0xffffffff`）→ `link set rmnet_ipa0 up` → `link set rmnet_aera mtu <mtu> up` →
  `addr add <addr>/<prefix> dev rmnet_aera`。
- **期望**：`rmnet flags 0xbc000071/0xffffffff (default)`、`Creating RMNET interface`、
  `RMNET interface and IPv4 address configured`。
- **超时**：rtnetlink ACK 3 s。
- **失败分支**：`Mobile network interface is already in use`（有残留链路）、
  `Cannot create mobile network interface`、`Kernel rejected rmnet link (errno N)`、
  `Missing network interface rmnet_ipa0`。
- **现场恢复**：残留链路 → `disconnect-async`（`Stop()` 会 `link del`）；或手工
  `ifconfig rmnet_aera down` 后重连。**注意**本 recovery 没有 `ip`、`route`、`ping` 二进制（只有
  `ifconfig` 与 `toybox ping`），所以不要试图用 `ip link del` 清理。

### S14 IPA 内核 ioctl（op 6 / 7 / 5）

- **动作**（`session.cpp:1092-1098`、`runtime.cpp:285-312`）：op 6（聚合 `{6,0x1e,0,0,0,0}`）、
  op 7（格式 `{7,0x3e,16384,32,0,0}`）、op 5（mux/netdev 注册，把 `rmnet_aera` 写进 word 3..5）。
- **期望**：`IPA request op 6 words 6 30 0 0 0 0` … `IPA data channel programmed (aggregation 30/62, mux 1)`。
- **容忍（必须理解）**：op 6 / op 7 返回 `EINVAL(22)` 是**良性**的——持久上下文里该编程已生效。
  T55 实测：重连时 op 6、op 7 都 EINVAL，op 5 仍成功，`rmnet_aera` `rx_bytes 0→420`、ping 5/5。
  日志 `IPA op 6 returned EINVAL; treating as already programmed`。**把这两个 EINVAL 当致命错误就是 bug**
  （这正是 T52 失败、T56 修复的那一处）。
- **失败分支**：op 5 失败或任何其他 errno → `The kernel IPA data ioctl failed (errno N)`。
- **现场恢复**：重新 `connect`（第二次必然命中容忍分支）；不要因 op 6/7 的 EINVAL 判"数据面死"。

### S15 地址与默认路由

- **动作**（`session.cpp:1070-1087`、`:1100`）：`WDS 0x2d`（mask `0x2310`）取 addr(0x1e)/gateway(0x20)/
  mask(0x21)/dns(0x15,0x16)/mtu(0x29)；`route add default via <gw> dev rmnet_aera metric 30000`。
- **期望**：`Received IPv4 configuration`；`/proc/net/route` 有 `rmnet_aera` 默认路由且第 7 字段为 `30000`
  （`/proc/net/route` 列序：Iface, Destination, Gateway, Flags, RefCnt, Use, **Metric**, Mask, MTU, Window, IRTT，T43）。
- **超时**：12 s（QMI）；rtnetlink 3 s。
- **失败分支**：`WDS returned incomplete IPv4 parameters`；路由加失败只记 `Route control: <err>`（`required=false`）。
- **现场恢复**：有地址无路由 → `disconnect-async` 后重连。

### S16 resolver（仅 WiFi 载波不在时）

- **前置**：`WifiCarrierUp()` 为假（`/sys/class/net/wlan0/carrier` != `1`，`runtime.cpp:423`）。
- **动作**（`session.cpp:193-237`）：先删掉"载波已掉却仍残留的 wlan0 默认路由"；`lstat /etc/resolv.conf`
  必须是普通文件或不存在；`statfs` 必须是 tmpfs/ramfs（`0x01021994` / `0x858458f6`）；
  写 `nameserver <dns1>\nnameserver <dns2>`；同时 `property_set("net.dns1"/"net.dns2")`。
- **期望**：`Resolver /etc/resolv.conf taken over for cellular data: wrote 2 line(s), N bytes; the file did not exist before`。
- **失败分支**：`Unsupported recovery resolver file`、`Resolver configuration is not in volatile recovery memory`、
  `Cannot configure mobile DNS`。
- **现场恢复**：见 §7（不得把 `resolv.conf` 变成符号链接或持久文件）。

### S17 connected 与稳态

- **期望**：`status.json` `connected:true`、`state:"connected"`、`message:"Mobile data connected"`、
  `interface:"rmnet_aera"`、`address`/`gateway`/`dns1`/`dns2`/`mtu`/`technology`；
  `provider.log` 末行 `Cellular connected; Wi-Fi remains preferred`。
- **之后**：`WatchNetwork()` 线程每 250 ms 跑一次 `Dns()`；主循环每 2.5 s 一次 `Signal()`，
  每次循环先查 `subsys8/state` 与 `WDS 0x22`。
- **失败分支**：`The modem stopped`（同时 `DisownModem()` + 丢弃持久上下文）、
  `Mobile data bearer disconnected`、网络线程异常（经 `network_error` 在主循环抛出）。
- **现场恢复**：§7。

---

## 4. 数据呼叫生命周期状态机

状态写在 `status.json` 的 `state` 字段（`Phase()`，`runtime.cpp:63-67`），同时是页面上那句状态文字的来源
（`skyward-ui/src/app/cellular.rs` 的 `standing()`）。`working`（进程内原子量）表示"有 worker 线程在跑"，
`enabled` 表示"用户要求开着"，`cancel` 表示"已被要求停止"。

### 4.1 状态集

| `state` | 含义 | `enabled` | `working` | `connected` |
|---|---|---|---|---|
| `off` | 未启用（开机初值与正常收尾） | false | false | false |
| `starting` | 已接受请求，开始准备 modem（`session.cpp:520`） | true | true | false |
| `initializing` | 准备所选 SIM / 激活应用（`:739`、`:53`） | true | true | false |
| `pin_required` / `puk_required` / `blocked` / `absent` | SIM 卡状态阻止继续（`:67-71`） | true | true | false |
| `verifying_pin` | 已收到 PIN，正在提交（`:89`） | true | true | false |
| `registering` | 等 LTE/PS 注册（`:757`） | true | true | false |
| `connecting` | 建立数据会话（`:1058`） | true | true | false |
| `connected` | 数据呼叫成立（`:1108`） | true | true | true |
| `stopping` | 正在拆除（`daemon.cpp:15`） | true→false | true→false | false |
| `waiting` | 连接意外丢失，等待自动重试（`daemon.cpp:35`） | true | true | false |
| `error` | 失败并已放弃（`daemon.cpp:43`） | false | false | false |

### 4.2 四条命令 × 状态

`connect` 的"同参数"判定（`daemon.cpp:191-206`）：`same_apn = (apn == status.apn) || (!apn.empty() && apn ==
status.effective_apn)`；`same_sim = (sub == status.subscription) || (sub != 0 && sub ==
status.active_subscription)`。

| 状态 | `connect`（**同** APN 同 SIM） | `connect`（**不同** APN 或 SIM） | `disconnect`（阻塞） | `disconnect-async` | `verify-pin` |
|---|---|---|---|---|---|
| `off` / `error` | 回 `OK`，起新 worker → `starting` | 回 `OK`，起新 worker → `starting` | 立即回 `OK`（无 worker，幂等） | 回 `OK`（置 `cancel`；下一次 connect 会清掉，`daemon.cpp:209`） | 回 `SIM state changed. Check the selected SIM and try again` |
| `starting`/`initializing`/`registering`/`connecting` | 回 `OK`，**不**新起会话（幂等：不重复拨号） | 回 `Mobile data is already active or starting. Disconnect before changing APN or SIM`（**拒绝**） | 等到 worker 结束（≤60 s）→ `OK`；超时 → `Modem is still stopping. Reboot before flashing` | 回 `OK`，置 `cancel`，worker 在下一个检查点退出 → `stopping` | 回 `SIM state changed. …`（不在 `pin_required`） |
| `pin_required` | 回 `OK`（幂等，等 PIN） | 拒绝，同上一行 | 同上 | 同上 | **回 `OK`** → `verifying_pin`；条件不符 → `SIM state changed. Check the selected SIM and try again` |
| `verifying_pin` | 回 `OK`（幂等） | 拒绝 | 同上 | 同上 | 拒绝（`pending_pin` 非空或状态已变） |
| `connected` | 回 `OK`，**不重拨**（幂等） | 拒绝 | 拆呼叫 → `OK` | 回 `OK` → `stopping` | 拒绝 |
| `stopping`（`cancel` 已置、worker 仍在跑） | **回 `Mobile data is stopping; try again`**（**拒绝**，见 4.4） | 同左 | 等 worker 结束 → `OK` | 回 `OK` | 拒绝 |
| `waiting`（自动重试中） | 回 `OK`（幂等；重试继续） | 拒绝 | 停止重试 → `OK` | 回 `OK` | 拒绝 |

**被拒绝的转移及原因**

| 被拒转移 | 回复原文 | 为什么必须拒 |
|---|---|---|
| 已激活时改 APN / 改 SIM | `Mobile data is already active or starting. Disconnect before changing APN or SIM` | 换 APN 需要新的 WDS 会话；在同一 modem 上并行两个会话会抢 mux 与 QMI 客户端 |
| `cancel` 已置时再 connect | `Mobile data is stopping; try again` | worker 会因 `cancel` 退出，此时答 `OK` 等于**静默丢弃**这次请求（`daemon.cpp:201-204` 注释原文） |
| 非 `pin_required` 时提交 PIN | `SIM state changed. Check the selected SIM and try again` | 防止把 PIN 提交给另一张卡或另一个请求（同时校验 `request`、`id`、`retries>0`、`ValidPin`） |
| 未知命令 | `ERROR` | 保持"有答必为一句文本"的协议形状；`status` 不是命令，回 `ERROR` 属正常（T52） |
| 非 root 客户端 | 不回复，直接关闭连接 | `SO_PEERCRED` 的 uid 必须为 0（`daemon.cpp:156-157`） |

### 4.3 状态图（文字版）

```
off ──connect──▶ starting ──▶ initializing ──▶ [pin_required ⇄ verifying_pin] ──▶ registering
                    │                                    │
                    │                                    └─(puk/blocked/absent)──▶ error
                    └──────────────▶ connecting ──▶ connected ──(bearer 掉)──▶ waiting ──┐
                                                        │                                │
                                        disconnect-async│                                │5/10/20…60 s 退避
                                                        ▼                                │
                                                     stopping ──(worker 退出)──▶ off ◀─────┘
                                                        │
                                                   (清理失败) ──▶ error + "Do not flash; reboot recovery if this persists"
```

- **`waiting` 的自动重试**只在"这次连接曾经成功过"时发生（`was_connected`，`daemon.cpp:13,34`）；
  第一次就失败的会话**不会**自动重试，必须重新 `connect`（避免无人看守的重试风暴）。
- 清理失败（`Stop()` 连抛）会停止重试并进入 `error`，文案
  `Mobile cleanup incomplete: <原因>. Do not flash; reboot recovery if this persists`（`daemon.cpp:20-30`）。

### 4.4 已知竞态（必须按此编写调用方）

1. **`connect` 的 `OK` 早于"连上"**：`OK` 在 worker 线程启动时就回了（`daemon.cpp:214`），
   `connected` 要几秒后才出现。调用方必须**轮询 `status.json`**，不能把 `OK` 当"已连上"。
2. **关→开必须等收尾**：`disconnect-async` 之后立刻 `connect`，若 worker 还没退出会得到
   `Mobile data is stopping; try again`。正确顺序：发 `disconnect-async` → 轮询 `status.json` 直到
   `state:"off"`/`connected:false` → 再 `connect`（A6 实测 ~1 s 完成）。
3. **旧 worker 的 join 会推迟回复**：`connect` 在起新 worker 前会 `join` 旧线程（`daemon.cpp:208`）。
   极端情况下回复可能超过客户端 500 ms 超时——此时**不要重试**，重试会得到"already active"的误导文案；
   应改为轮询 `status.json`。
4. **`effective_apn` 使空 APN 幂等**：先 `connect {"apn":""}`，再 `connect {"apn":"ctnet"}`
   会被判为"同参数"而回 `OK`、不重拨（`daemon.cpp:198`）。要强制重拨必须先 `disconnect-async`。

---

## 5. 守护进程 socket 协议

### 5.1 传输与访问控制

| 项 | 值 | 证据 |
|---|---|---|
| 地址族/类型 | `AF_UNIX` + `SOCK_SEQPACKET`（**不是** `SOCK_STREAM`） | `daemon.cpp:143`、`mobile.rs:113` |
| 路径 | `/dev/socket/aera-cellular` | `client.hpp:15`、`mobile.rs:17` |
| 权限 | `chmod 0600`，启动时先 `unlink` 再 `bind`，`listen(4)` | `daemon.cpp:145-147` |
| 访问控制 | `SO_PEERCRED` 的 `uid` 必须为 `0`，否则连接被静默关闭 | `daemon.cpp:156-157` |
| 单帧上限 | 1024 字节；`count<=0` 或 `>=1024` 的帧被静默丢弃 | `daemon.cpp:159-160` |
| 回复 | 一条文本帧（`OK` 或错误文案），无 JSON | `daemon.cpp:218` |
| 进程互斥 | `/tmp/aera-cellular-daemon.lock` 上的 `flock`（`LOCK_EX` + `LOCK_NB`，非阻塞独占）；抢不到锁**静默 `return 1`** | `daemon.cpp:141-142` |
| 目录要求 | `/tmp/aera-cellular` 必须是 tmpfs/ramfs（`0x01021994`/`0x858458f6`），否则 `return 1` | `daemon.cpp:138-140` |

`toybox nc -U` 是 `SOCK_STREAM`，**驱动不了**这个 socket（`MEMORY.md:162`）；需要一个 `SOCK_SEQPACKET` 客户端
（工程内 `aera-ctl`）。设备上没有 `aera-ctl` 时用 `recovery` 页面，或按 §7 自行 push 一个静态客户端。

### 5.2 四条命令

| 命令 | 请求形状（逐字） | 成功回复 | 错误回复（逐字） |
|---|---|---|---|
| `connect` | `connect {"apn":"<APN>","subscription":<0/1/2>}` | `OK` | `Invalid connect request`（JSON 或字段类型不符）/ `Invalid APN or SIM selection`（APN >100 字节或含 `[A-Za-z0-9._-]` 以外字符；订阅号不在 0..2）/ `Mobile data is already active or starting. Disconnect before changing APN or SIM` / `Mobile data is stopping; try again` |
| `disconnect` | `disconnect` | `OK` | `Modem is still stopping. Reboot before flashing`（60 s 内 worker 未退出） |
| `disconnect-async` | `disconnect-async` | `OK`（立即） | —（任何状态都回 `OK`） |
| `verify-pin` | `verify-pin {"pin":"<4–8 位数字>","request":"<pin_request>","id":"<sim_id>"}` | `OK` | `SIM state changed. Check the selected SIM and try again` |

**请求要点**

- `apn` 允许**空串**：字符检查对空串恒真（`daemon.cpp:190`），空 APN 才是默认用法（APN 跟随 SIM）。
- `subscription` 必须是 JSON 整数；`0` 表示"由 modem 决定"，`1`/`2` 是逻辑订阅号（`sim.hpp:40-46`）。
- `verify-pin` 的三个字段必须同时给出；`request` 与 `id` 取自 `status.json` 的 `pin_request`、`sim_id`
  （由 provider 每次 UIM 轮询刷新，`session.cpp:62-66`）。**PIN 不落盘、不写日志**（`daemon.cpp:179-181`、
  `runtime.cpp:11-14` 的 `ClearPin`）。
- 页面用的就是这三条（`ui.rs:3462-3475`、`mobile.rs:57-72`）；页面 1 s 轮询一次状态（`ui.rs:1239`）。

### 5.3 超时

| 调用方 | 命令 | 超时 | 说明 |
|---|---|---|---|
| 页面 / `mobile.rs` | 全部 | **500 ms** | `mobile.rs:29`、`client.hpp:28` 默认值。四条命令中三条立即答复，`disconnect` 例外 |
| CLI `aera-cellular-provider disconnect` | `disconnect` | **65 000 ms** | `daemon.cpp:128-130`，专门为阻塞式 `disconnect` 留的 |
| 备份/还原 `StorageLease` | `disconnect` | **65 000 ms** | `client.hpp:52-64`：先阻塞 `disconnect` 再取 `LOCK_EX` 租约 |
| 服务端 | `disconnect` | **60 000 ms** | `daemon.cpp:46-50`：`cancel=true` 后最多等 60 s |

### 5.4 哪一条**绝不能**在 UI 线程里用

**`disconnect`（阻塞式）。** 理由有三，全部来自代码：

1. 服务端会等到 worker 真正退出，上限 60 s（`daemon.cpp:46-50`）；页面客户端的超时只有 500 ms
   （`mobile.rs:29`），所以页面必然先报超时，而**拆除仍在后台继续**——用户看到"失败"，实际呼叫已断。
2. 若在 UI 线程同步等待，页面会僵住最多 60 s（渲染与输入全部停止）。
3. 它还会被 `StorageLease` 用来做"停止后才能备份"的前置（`client.hpp:52-64`），与数据面共用同一把锁；
   从 UI 触发会把存储租约与数据呼叫耦合在一起。

页面固定使用 `disconnect-async`（`ui.rs:3465` → `mobile.rs:64-66`），随后靠 `status.json` 对账
（`ui.rs:3040-3046` 的 `adopt_cellular`）。`disconnect` 只留给命令行与存储流程。

---

## 6. 异常契约

**统一捕获模型**：`Worker` 捕获 `Session::Connect` 抛出的任何 `std::exception`（`daemon.cpp:12`），把它存成
`failure`；`Stop()` 抛出的异常在循环里被捕获并改写为
`Mobile cleanup incomplete: <原因>`（`daemon.cpp:19-30`）；`ConnectData` 在栈展开前先把原因写进
`provider.log`（`session.cpp:559-575`）。因此**每次失败都会留下两条痕迹**：`status.json` 的
`state:"error"` + `message`，以及 `provider.log` 的 `Cellular data setup failed: <原因>`。

用户可见文案 = `status.json.message`（页面直接显示）。下表"残留状态"指失败后设备上仍存在什么。

### 6.1 传输层（QRTR / QMI）

| 异常类 | 抛出点 | 捕获点 | 用户可见文案 | 残留状态 |
|---|---|---|---|---|
| 应答超时 | `qmi.hpp:99` `Modem response timed out` | `Worker`（`daemon.cpp:12`）；`Signal()`/`LteServiceAvailable()` 内部各自吞掉并 `CheckCancelled()` | `Modem response timed out` | modem 与 IPA 仍 `ONLINE`；无数据呼叫；`state:"error"` |
| QMI 拒绝 | `qmi.hpp:162-169`，格式 `QMI error <code> (<NAME>, message 0x<msgid>)[ [service <svc>]][ [call reason <a>/<b>]]` | 同上 | 同左（例：`QMI error 70 (INVALID_OPERATION, message 0x0020) [service 1]`） | 取决于拒绝点；`WDS 0x20` 被拒时无 handle、无接口 |
| 固件重启（SSR） | `runtime.cpp:140-152` `The modem subsystem restarted (crash_count <a> -> <b>); restart the recovery` | 经 `QmiClient` 的失败钩子（`qmi.hpp:127-139`、`session.cpp:143-145`）在超时**之前**抛出 | 同左 | 上下文已失效（`DisownModem()`+`ResetModemContext()`），`subsys8` 可能自恢复为 `ONLINE` 但 QMI 不可用 |
| QRTR 传输不可用 | `qmi.hpp:74` `QRTR transport is unavailable`；`qmi.hpp:80` `Modem transport send failed: <err>`；`:90` `Modem transport poll failed`；`:96` `Modem transport receive failed`；`:104` `Cannot identify local QRTR node` | 同上 | 同左 | 无客户端建立，modem 状态不变 |
| 帧解析异常 | `qmi.hpp:143` `Qmi request too large`；`:152` `Invalid QMI response length`；`:155` `Truncated QMI header`；`:157` `Invalid QMI field`；`:161` `Missing QMI operation result` | 同上 | 同左 | 同上（**这类异常说明协议解析与固件不符，必须停手取证**） |

### 6.2 取消

| 异常类 | 抛出点 | 捕获点 | 用户可见文案 | 残留状态 |
|---|---|---|---|---|
| 连接被取消 | `runtime.cpp:92`、`qmi.hpp:85` `Connection cancelled` | `Worker`；`daemon.cpp:42` 在退出时**清空** failure，因此正常关闭不会显示错误 | 不显示（收尾文案为 `Mobile data is off`） | 见 §4.3 的收尾路径 |

### 6.3 环境与所有权

| 异常类 | 抛出点 | 捕获点 | 用户可见文案 | 残留状态 |
|---|---|---|---|---|
| 无可用 modem 控制面 | `runtime.cpp:164` `No supported Qualcomm modem control was found`；`:166` `The kernel has no QRTR modem transport` | daemon 启动时写入 `status["available"]=false`（`daemon.cpp:148-151`）；connect 时由 `StartModem` 抛（`session.cpp:466`） | 同左 | `state:"off"`、`available:false`，页面不提供开关 |
| modem 已被别人启动 | `session.cpp:475-476` `The modem is already running outside AERA mobile data; reboot recovery first` | `Worker` | 同左 | modem 保持 `ONLINE`，**provider 不接管**；唯一恢复 = 重启 recovery |
| 存储操作占着租约 | `session.cpp:462` `Finish the current storage operation first` | `Worker` | 同左 | 什么都没动 |
| 内核模块缺失/不兼容 | `runtime.cpp:283` `Missing or incompatible kernel module: <name>` | `Worker` | 同左 | 之前已加载的模块保持 |
| 固件查找路径不可写 | `session.cpp:157` `Cannot configure the modem firmware lookup path`；`:173` `Cannot restore the global firmware lookup path` | `Worker`；恢复失败只记日志（`session.cpp:569-572`） | 同左 | knob 可能停在覆盖值（见 §8.4 的风险说明） |
| 助手未就绪 | `session.cpp:497` `Vendor modem storage services are not ready` | `Worker` | 同左 | modem 未启动 |
| modem 启动超时/异常态 | `session.cpp:665` `Modem startup timed out`；`:656` `MSS is in an unexpected state during startup: <state>` | `Worker` | 同左 | `subsys8` 停在 `OFFLINING`/异常值；固件 knob 已在抛错前恢复（`session.cpp:659-664`） |
| QMI 服务缺失 | `session.cpp:183` `Required modem service <N> is unavailable`；`:695` `Modem QMI data services unavailable` | `Worker` | 同左 | modem `ONLINE` 但无客户端；需重新 connect |

### 6.4 SIM

| 异常类 | 抛出点 | 捕获点 | 用户可见文案 | 残留状态 |
|---|---|---|---|---|
| 无可用应用 | `session.cpp:56` `The selected data SIM has no provisioning application` | `Worker` | 同左 | 卡状态见 `status.sims[]` |
| 初始化超时 | `session.cpp:76` `SIM initialization timed out` | `Worker` | 同左 | 同上 |
| 卡不在 | `session.cpp:75` `Selected SIM is not present` | `Worker` | 同左 | 同上 |
| 槽位不支持 | `session.cpp:59` `Unsupported SIM slot` | `Worker` | 同左 | 同上 |
| 提交前卡变了 | `session.cpp:93` `SIM changed before PIN verification` | `WaitForSim` 内部 → 记 `pin_result.outcome="unknown"`（`session.cpp:96-103`） | `state:"pin_required"` 持续 | 卡未被解锁；可重试 verify-pin |
| PIN 被拒 | `session.cpp:96`（`QmiError` → `outcome="failed"`） | 同上 | `state:"pin_required"` + `pin_result{outcome:"failed"}` | 剩余次数见 `pin_retries`；**不自动重发** |
| PIN 校验 | `sim.hpp:80-82` `ValidPin`（4–8 位数字） | `daemon.cpp:173` | `SIM state changed. Check the selected SIM and try again` | 请求被丢弃 |

### 6.5 注册与数据通路

| 异常类 | 抛出点 | 捕获点 | 用户可见文案 | 残留状态 |
|---|---|---|---|---|
| 明确被拒注册 | `session.cpp:783` `NAS explicitly reports registration denied` | `Worker` | 同左 | modem `ONLINE`，未注册 |
| LTE 业务不可用 | `session.cpp:850` `Carrier LTE service is unavailable or restricted` | `Worker` | 同左 | 同上 |
| 无 `rmnet_ipa0` | `session.cpp:854` `rmnet_ipa0 is absent after RMNET module loading` | `Worker` | 同左 | IPA 未上电（回 S2/S3） |
| WDA 格式不兼容 | `session.cpp:881` `WDA returned an incompatible data format` | `Worker` | 同左 | 持久上下文未完成，下次 connect 重走 bring-up |

### 6.6 拨号与地址

| 异常类 | 抛出点 | 捕获点 | 用户可见文案 | 残留状态 |
|---|---|---|---|---|
| 无 handle | `session.cpp:1063` `WDS returned no data handle` | `Worker` | 同左 | 无链路、无地址 |
| 会话未连 | `session.cpp:1068` `WDS data session is not connected` | `Worker` | 同左 | 同上 |
| IPv4 参数不全 | `session.cpp:1077` `WDS returned incomplete IPv4 parameters` | `Worker` | 同左 | 同上 |
| MTU 非法 | `session.cpp:1080` `Invalid cellular MTU` | `Worker` | 同左 | 同上 |
| 掩码非法 | `runtime.cpp:400` `Missing IPv4 netmask`；`:403` `Invalid IPv4 netmask` | `Worker` | 同左 | 同上 |
| APN 解析失败 | `session.cpp:1049` `Enter the carrier APN in AERA mobile-data settings` | `Worker` | 同左 | `status.effective_apn=""`、`apn_candidate*` 记录被拒原因 |

### 6.7 链路与路由（rtnetlink）

| 异常类 | 抛出点 | 捕获点 | 用户可见文案 | 残留状态 |
|---|---|---|---|---|
| 链路已存在 | `runtime.cpp:358` `Mobile network interface is already in use` | `Worker` | 同左 | 旧 `rmnet_aera` 仍在（须先 `disconnect-async`） |
| 建链失败 | `runtime.cpp:381` `Cannot create mobile network interface`；`:391` `Kernel rejected rmnet link (errno N)` | `Worker` | 同左 | 无链路 |
| 地址/路由失败 | `runtime.cpp:266-272`：先记 `Route control: <细节>`，再抛 `Network interface configuration failed` | `Worker`；`required=false` 的调用（删残留 wlan0 路由、`link del`）**只记日志** | `Network interface configuration failed` | 可能留下半配置（地址有、路由无） |
| rtnetlink 超时 | `runtime.cpp:258`、`:383` `Route control timed out` | 同上 | 同上 | 同上 |
| 内核拒绝具体请求 | `runtime.cpp:266` `Kernel rejected <link/addr/route> <add/del> (errno N)` | 同上 | 同上 | 同上 |

### 6.8 resolver

| 异常类 | 抛出点 | 捕获点 | 用户可见文案 | 残留状态 |
|---|---|---|---|---|
| 文件类型不支持 | `session.cpp:218` `Unsupported recovery resolver file` | 网络线程 → `network_error` → 主循环抛（`session.cpp:1111-1113`） | 同左 | 呼叫仍连着，但 DNS 未接管 |
| 不在易失内存 | `session.cpp:224` `Resolver configuration is not in volatile recovery memory` | 同上 | 同左 | 同上（**保护：不往持久分区写 resolver**） |
| 写失败 | `session.cpp:231` `Cannot configure mobile DNS` | 同上 | 同左 | 同上 |

### 6.9 收尾与循环

| 异常类 | 抛出点 | 捕获点 | 用户可见文案 | 残留状态 |
|---|---|---|---|---|
| 清理不完整 | `daemon.cpp:23` `Mobile cleanup incomplete: <原因>` | `daemon.cpp:19-30`（每秒重试 `Stop()`，不放弃） | `Mobile cleanup incomplete: … . Do not flash; reboot recovery if this persists` | 链路/路由/resolver 可能残留；**禁止刷机**，重启 recovery |
| modem 掉了 | `session.cpp:1120` `The modem stopped` | 主循环 → `Worker` | 同左 | `DisownModem()`+丢弃上下文；`state:"error"`（或 `waiting` 重试） |
| 承载断开 | `session.cpp:1124` `Mobile data bearer disconnected` | 同上 | 同左 | 已连过 → `waiting` 退避重试 |
| 析构期清理失败 | `session.cpp:110` `mobile cleanup: <原因>`（只写 stderr） | 无人捕获 | 不显示 | 同上，属已知残留 |

### 6.10 被容忍的情况（**不是**故障，不要修）

| 现象 | 为什么良性 | 证据 |
|---|---|---|
| IPA ioctl **op 6 / op 7** 返回 `EINVAL(22)` | 聚合与格式编程的生命周期长于 netdev；重连时持久上下文里已生效。op 5（mux 注册）仍成功，流量正常。日志 `IPA op 6 returned EINVAL; treating as already programmed` | `runtime.cpp:299-307`；T55 实测（op 6、op 7 都 EINVAL，op 5 成功，ping 5/5、`rx_bytes 0→420`）；T56 把它改为无条件容忍 |
| `QMI error 74`（`QMI_ERR_NOT_YET_AVAILABLE`） | 服务在、状态还没到；注册轮询必须等过去 | `session.cpp:778-782`、`cellular.rs:30`、`:403-405` |
| `WDS 0x20` 拒绝里**没有** call-end reason TLV | 本机固件就是这样答；"缺失"本身是结论，provider 会把它写进错误文案 | `cellular.rs:1007-1029`；§6.46/§6.47 |
| `Direct firmware load for <x>.mdt failed with error -2` + `Falling back to sysfs fallback` | PIL 的第一次直接加载必然失败，真正加载走 ueventd → `/etc/firmware` | §6.26、T24、T37 |
| `avc: denied … comm="rmt_storage" … tclass=qipcrtr_socket permissive=1` | SELinux 为 permissive，放行 | §6.34 |
| `aera-ctl 'status'` 回 `ERROR` | 没有 `status` 命令；有答即活着，状态从 `status.json` 读 | `daemon.cpp:161-162`；T52 |
| `stat -c %s /sys/module/firmware_class/parameters/path` 恒为 4096 | sysfs 的 `stat` 大小不反映内容；比 firmware knob 要**比字符串** | `MEMORY.md:171` |
| `subsys8` 开机读 `OFFLINING` | 首次 connect 才加载 `modem_loader.ko` | `odin.toml:180-196`、`MEMORY.md:171` |
| `ping` 报 `socket SOCK_DGRAM 1: Permission denied` | `/proc/sys/net/ipv4/ping_group_range` 为 `1 0`；root 也要先放开 | T43/T55 |

---

## 7. 现场恢复手册

**通用取证三件套**（任何症状先做，全部只读）：
```
cat /tmp/aera-cellular/status.json
tail -n 60 /tmp/aera-cellular/provider.log
cat /sys/bus/msm_subsys/devices/subsys8/state /sys/bus/msm_subsys/devices/subsys8/crash_count \
    /sys/bus/msm_subsys/devices/subsys0/state
```
`provider.log` 里每一行都以 `aera-cellular: ` 开头（`runtime.cpp:70`）；`status.json` 每字段一读，
本 recovery 没有 `jq`，用 `tr ',' '\n' < /tmp/aera-cellular/status.json | grep '"state":'` 之类的写法（T52）。

### 7.1 症状 → 判别 → 恢复

| # | 症状 | 怎么判别 | 现场恢复 |
|---|---|---|---|
| W0 | `cat /sys/bus/msm_subsys/devices/subsys8/state` 返回 `Permission denied` | `id` 不是 `uid=0`；`getprop sys.boot_completed` = 1 | **不是蜂窝故障**：设备在系统模式（§6.28 的 tell）。`adb reboot recovery` 或页面「重启到 recovery」 |
| W1 | 没有 `/dev/socket/aera-cellular` | `ls -l /dev/socket/`；`getprop ro.aera.boot` | `ro.aera.boot` 不是 `1` → `setprop ro.aera.boot 1` 后 `sh /system/bin/aera-cellular-launch.sh &`；daemon 抢不到锁会静默退出 → 检查 `/tmp/aera-cellular-daemon.lock` 是否被别的进程持有 |
| W2 | `status.json` 是旧的（`pid` 不在 `/proc`，或 `boot_id` ≠ 本靴） | 对比 `cat /proc/sys/kernel/random/boot_id` | 页面会把它当作"无状态"（`Cellular::running()` 要求 `boot_id` 相符且进程活着，`app/cellular.rs`）。旧文件可留；**不要**在 provider 运行时删 `/tmp/aera-cellular` |
| W3 | `subsys0` ≠ `ONLINE`，`/sys/class/net` 无 `rmnet_ipa0` | `dmesg` 里搜 `ipa_fws` | 回 S2/S3。**`/dev/ipa` 只能写一次**；已写过 → 重启 recovery |
| W4 | 有 `rmnet_ipa0`，但 QMI 服务一直不齐 | `provider.log` 的 `published QRTR endpoints: N`；`ls /proc/*/comm` 里找 `rmt_storage` 与 `tftp_server` | `N=0` → QRTR 无应答（modem 未起或崩溃，看 W7）；缺助手 → 按 S4 手工起，然后 `disconnect-async` + `connect` |
| W5 | `connect` 回 `Mobile data is already active or starting…` 或 `Mobile data is stopping; try again` | `status.json` 的 `state`、`connected`、`enabled` | 前者：参数变了要先 `disconnect-async`，等 `state:"off"` 再 connect（§4.4）；后者：等收尾（≤60 s），**不要**重复 connect |
| W6 | `The modem is already running outside AERA mobile data; reboot recovery first` | `subsys8/state` = `ONLINE` 且 `cat /tmp/aera-cellular/modem-owner` 不存在或 ≠ 本靴 `boot_id` | 本靴的 modem 是别人（上一次会话或系统）启动的。唯一恢复 = 重启 recovery（不得写 `subsys8/state`、不得 unbind） |
| W7 | `The modem subsystem restarted (crash_count N -> M); restart the recovery` | `cat …/subsys8/crash_count`；`dmesg` 里数 `Restart sequence for modem completed` 出现的次数 | **不要原地重试**：重启 recovery 后重新 connect。若反复出现，先确认 IPA 已在线（`odin.toml:180-185`：IPA 未上电时 modem 上线约 7 s 后 `enl2_dl` 崩溃） |
| W8 | `SIM Absent` | `status.json` 的 `sim_state`、`sims[]`；`UIM 0x2f` 是否有卡 | 卡没插好/卡座问题；换卡后重新 connect。§6.34 起 provision 序列可把 `Absent` 修成 `Ready` |
| W9 | `pin_required` / `puk_required` / `blocked` | `status.json` 的 `pin_retries`、`pin_request`、`sim_id` | `pin_required`：在页面输 PIN（走 §5 的 `verify-pin`，四个条件全对才接受）；`puk_required`/`blocked`：**本设计不解 PUK**，去 Android 里解锁 |
| W10 | `Carrier LTE service is unavailable or restricted` | `provider.log` 的 `LTE service check: available=… forbidden=… rejection-indicator=…` | 载波侧问题（无覆盖/欠费/被拒）；先确认 IPA 在线与订阅绑定；同靴第二次 connect 不等待注册，可重试一次 |
| W11 | `connected:true` 但**没有下行** | `cat /sys/class/net/rmnet_aera/statistics/rx_bytes`（两次采样）；`/proc/net/route` 里蜂窝是否**唯一**默认；APN 是否 `IMS` | 看 §6.10 的假阳性清单；APN 是 `IMS`/`MMS`/`XCAP`/`SOS` → 解析错，在页面显式填 APN；确认 `ifconfig wlan0 down` 后仍不通（否则测的是 WiFi） |
| W12 | `Enter the carrier APN in AERA mobile-data settings` | `provider.log` 的 `APN verdict:` 行 | 该卡没有可用的互联网 APN（或全是专用 profile）；页面手填 APN 后重连 |
| W13 | 两条默认路由并存、流量没走蜂窝 | `awk 'NR>1 && $2=="00000000" {print $1, $3, $7}' /proc/net/route`（metric 是第 7 字段） | **这是设计**：WiFi metric 0 优先。要验证蜂窝必须 `ifconfig wlan0 down`；`ifconfig wlan0 up` 后路由不会立刻回来，wpa_supplicant 会在几秒内自行重加（T43/T55） |
| W14 | `/etc/resolv.conf` 的 mtime 每次 WiFi 关联都变 | `stat /etc/resolv.conf`；`grep -c 'Resolver /etc/resolv.conf taken over' /tmp/aera-cellular/provider.log` | T58 之后不应发生（`Dns()` 以 `WifiCarrierUp()` 为门）。若仍发生：确认 `/sys/class/net/wlan0/carrier` 在关联期间是否为 `1`；不是则属 WiFi 侧问题，按 §8.2 记录 |
| W15 | `Mobile cleanup incomplete: …` / 残留 `rmnet_aera` | `ls /sys/class/net`；`/proc/net/route` | 不刷机；重启 recovery。残留链路也可先 `disconnect-async` 让 `Stop()` 做 `link del` |
| W16 | `Finish the current storage operation first` | 是否有备份/还原在跑（`StorageLease`） | 等它结束；不要 `rm` 锁文件（会破坏互斥） |

### 7.2 禁止动作（违反即可能整机复位或不可恢复）

| # | 禁止 | 为什么 | 替代 |
|---|---|---|---|
| R1 | **第二次**写 `/dev/ipa` | IPA 驱动状态机只消费第一次请求：`ipa_fw_load_sm_handle_event: ignore multiple requests to load FW`（§6.26） | 固件必须在**唯一一次**写之前就位；已错过 → 重启 recovery |
| R2 | 写 `subsysN/state`（`echo online` / `stop`） | `state` 是 `0444`；`/dev/subsys_modem` 写 `1`/`start`/`boot`/`modem` 全 `EINVAL`（§6.30） | 用 `modem_loader.ko`（S6）；复位用重启 |
| R3 | 写 `/sys/kernel/boot_adsp/ssr` | 等于**整机重启**，并落到无 root 的系统槽，`/tmp` 全丢、取证窗口关闭（§6.20l、`MEMORY.md:145`） | 需要干净复位就 `fastboot reboot recovery` |
| R4 | `unbind`/`bind` `subsys-pil-tz`（`4080000.qcom,mss` / `soc:qcom,ipa_fws`） | `Unable to request proxy unvote IRQ: -16`，且 modem 停在 `OFFLINING`、设备被 unbound；`bind` **也不会**加载固件（§6.24） | `/dev/ipa`（S3）+ `modem_loader.ko`（S6） |
| R5 | `rmmod`/`insmod`（含自制模块） | `ipa_loader.ko` 两次 insmod 后紧跟整机死亡；自制模块报 `disagrees about version of symbol module_layout` 或直接 panic（§6.19、§6.20） | 只用打包进 ramdisk 的 `modem_loader.ko`，且只由 provider 加载 |
| R6 | 直接 `kill` provider | Skyward 以 ~1 Hz 重拉非零退出的服务，**回来的是旧二进制**并抢走 socket（`MEMORY.md:164`） | 换二进制必须一条命令内完成：`kill -STOP <recovery pid>` → `kill -9 <provider pid>` → `rm -f /dev/socket/aera-cellular /tmp/aera-cellular-daemon.lock` → `setsid /tmp/<new> </dev/null >/tmp/prov.out 2>&1 &` → `kill -CONT <recovery pid>`（T52/T55） |
| R7 | 从 UI 线程发阻塞式 `disconnect` | 见 §5.4：服务端 60 s、客户端 500 ms，必然误报且冻结界面 | `disconnect-async` + 轮询 `status.json` |
| R8 | 在设备配置里写死 `ctnet` | 这台机器不是运营商定制机，只是插了电信卡；换移动/联通卡即失效（`MEMORY.md:172`） | 空 APN 默认（`ui.rs:1247`）；显式 APN 只作页面覆盖 |
| R9 | 把 `ipacm` 加进启动序列 | 洁净 A/B 已否证：无 ipacm、零进程、`wlan0` 关掉的条件下 ICMP 5/5 通（`MEMORY.md:159`）；厂商 ipacm 只认 XML 里写死的 `rmnet_data0..7` | 什么都不用加 |
| R10 | 用 `rmnet_ipa0.tx_dropped >= tx_packets` 判"数据面死" | 可用时该不等式照样成立（实测 11 vs 16，`MEMORY.md:160`） | 看 `rmnet_aera` 的 `rx_bytes` + 真实流量 |
| R11 | 把 IPA op 6/7 的 `EINVAL` 当致命错误 | 那是"已编程"，op 5 成功即正常（T55/T56、§6.10） | 让容忍分支生效 |
| R12 | `dmesg -c` | 销毁唯一证据（该镜像无 pstore/last_kmsg） | `dmesg > /tmp/snap.txt` 再 pull |
| R13 | remount `/vendor` 读写 / 改 `/vendor` 内容 | `/vendor` 是 erofs 只读；改只读分区会破坏 AVB | 需要落地的东西放 ramdisk（`/etc/firmware`、`/system/bin`）或 persist |
| R14 | 刷任何非 `boot_b` 分区 / 改活动槽 / 用裸 `adb reboot` | 与蜂窝无关的既有红线（`MEMORY.md:145`） | 只 `fastboot flash boot_b`、只 `fastboot reboot recovery` |
| R15 | 假设设备有 `ip` / `route` / `ping` 二进制 | 本 recovery 没有：只有 `ifconfig` 与 `toybox ping`（T43/T55） | `ifconfig` + `/proc/net/{route,fib_trie}` + `toybox ping`；provider 自己走原生 rtnetlink |
| R16 | 假设 `ps -A` 里能 grep 到 provider | 换过的二进制的 cmdline 是 `/tmp/<name>`；被 kill 的旧进程会以 zombie 形式留在被 STOP 的 recovery 下（T52） | 用 `status.json` 的 `pid`，或 `ps` 里 grep `provider` |
| R17 | 硬编码 QMI 端口 | 端口每靴漂移（§6.53 实测 NAS=57/WDS=61/UIM=60/DMS=68/WDA=63/DPM=59/MCFG=17） | 每阶段 `Discover()` 重扫（provider 已内建） |

---

## 8. WiFi 共存契约

### 8.1 路由与优先级

| 链路 | 默认路由 metric | 谁加 | 证据 |
|---|---|---|---|
| WiFi（`wlan0`） | **0**（内核 `rt_metric` 1 = 优先级 0） | `wlan.rs` 在 DHCP 租约落地/变化时 `iface::configure(...)` → `configure_metric(..., 1)` | `wlan.rs:1056-1058`、`iface.rs:97-99` |
| 蜂窝（`rmnet_aera`） | **30000** | provider 配好地址后 `route add default via <gw> dev rmnet_aera metric 30000` | `session.cpp:1100` |

- 内核按 metric 小者优先，因此**两条都在时 WiFi 承载流量**，蜂窝只作兜底（`session.cpp:1099` 注释
  "Prefer Wi-Fi while retaining the cellular route for fallback"）。
- **互不删除**：`configure_metric()` 先 `SIOCDELRT` 的只是**本接口自己的**默认路由（`iface.rs:136-143`），
  所以 WiFi 重新租约会重建它自己的路由，蜂窝那条不动；`Stop()` 也不碰 `wlan0` 的路由（T53 已核实：
  旧记录"拆除会加回 wlan0 路由"被推翻，真正加回路由的是 `wlan.rs` 的 DHCP 处理）。

### 8.2 resolver 归属

| 状态 | `/etc/resolv.conf` | `net.dns1/2` | 谁写 |
|---|---|---|---|
| 仅 WiFi（载波 `1`） | 不写（若之前被蜂窝写过则**立即还原**） | 还原成蜂窝写之前的值（且只在自己写过时才还原） | provider `RestoreDns()`（`session.cpp:238-259`） |
| 仅蜂窝（载波 `0`） | 写 `nameserver <dns1>\nnameserver <dns2>` | 设为蜂窝 DNS | provider `Dns()`（`session.cpp:226-232`） |
| 两者都在 | 归 WiFi：`Dns()` 第一行就是 `if(WifiCarrierUp()) { RestoreDns(); return; }` | 同左 | 同上（`session.cpp:193-201`） |

- **判据是载波，不是"连上"**：`WifiCarrierUp()` 只看 `/sys/class/net/wlan0/carrier == "1"`
  （`runtime.cpp:423`）。旧的 `WifiConnected()`（载波 + 地址 + 默认路由）在 DHCP 窗口内为假，导致
  **每次关联都把蜂窝 DNS 写进 `resolv.conf` 再还原**（T53 的 CONFLICT ③）；T58 已改为载波判据。
- **已接受的代价**：WiFi 载波起来了但始终拿不到地址（DHCP 失败）时，蜂窝 DNS 也不会被装
  （`session.cpp:196-200` 注释明确承认这一取舍：比每次关联都改写 resolver 更可接受）。
- **写盘纪律**：`/etc/resolv.conf` 必须是普通文件或不存在，且所在文件系统必须是 tmpfs/ramfs；
  否则 provider 抛异常而**不写**（`session.cpp:215-224`）——这是防止把 DNS 写进持久分区的保护。
- 两个"每链路一个文件"的 DNS 出口（供页面与 `magisk --check` 在别的进程里读）：
  `/skyward/run/wlan-dns`（`wlan.rs:1085-1095`，WiFi 掉线时删除，`wlan.rs:1213`）、
  `/skyward/run/cellular-dns`（只由 CLI 拨号路径写，`cellular.rs:708-719`；交付态下 CLI 被拒，故该文件
  不生成）。**蜂窝 DNS 的生效路径是 `/etc/resolv.conf`，不是这个文件。**
- 因为上面那个文件在交付态下不存在，recovery 侧自己把 provider 报的解析器读进来：
  `mobile.rs` 的 `dns()` 读 `status.json` 的 `dns1`/`dns2`（只在 `connected` 且地址非空时），
  `main.rs` 的 `network_servers()` 把它接在 `wlan-dns`、`cellular-dns` 之后并去重；页面（`ui.rs`
  的 `learn_servers`，时钟询问、更新检查、Magisk 检查与下载共用）和 `recovery magisk --check`
  都走这一个出口。顺序是 WiFi 优先：有 WiFi 租约时先问 WiFi 自己的服务器，蜂窝的只是追加。

### 8.3 故障切换

| 事件 | 系统行为 | 证据 |
|---|---|---|
| WiFi 掉线（`ifconfig wlan0 down` / 断开关联） | `IFF_UP` 清除 → 内核丢弃 `wlan0` 的路由；`Dns()` 还会删掉"载波已掉却仍残留的 wlan0 默认路由" → 蜂窝 metric-30000 成为**唯一**默认，流量自动切换，**不需要碰 provider** | `session.cpp:202-213`；A7 实测 ping 5/5 |
| WiFi 恢复 | `wpa_supplicant` 重新关联并自行重加地址与两条路由（几秒）；`ifconfig wlan0 up` **本身不恢复路由** | T43/T55 |
| WiFi 有载波但不可达（captive portal） | **不会**切到蜂窝：载波在 = WiFi 拥有 resolver 与路由 | **未验证**；需要一次 captive portal 实测（期望：`ping` 失败但 `state` 仍 `connected`），若要改行为必须改 §8.2 的门 |
| 蜂窝掉线而 WiFi 在 | `waiting` 退避重试，resolver 一直归 WiFi | `daemon.cpp:35-37`、§4.3 |

### 8.4 `firmware_class/parameters/path` 的窗口规则（最容易被忽视的一条）

**规则**：该 knob **只在 modem 固件加载期间**被覆盖，modem 一报 `ONLINE` 立即恢复；窗口外永远是原值。

| 时点 | knob 内容 | 证据 |
|---|---|---|
| 开机常态 | 空（内核默认，加载器搜索 `/etc/firmware`） | `main.rs:963-969` 注释、S1 的 `cat` |
| `PrepareFirmware()`（modem 启动前） | `/vendor/firmware_mnt/image` | `session.cpp:155-161` |
| modem 报 `ONLINE` 后（在 QMI 发现之前） | 恢复为原值（空则写 `"\n"`，读回仍是空） | `session.cpp:659-664`、`runtime.cpp:33`（`Read()` 去掉尾部换行） |
| bring-up 在 `ONLINE` 之前失败 | 在 `ConnectData` 的 catch 里恢复 | `session.cpp:566-572` |
| 第三方在窗口内改写过 | **保留对方的写入**，只记日志 `… was changed during the modem start; leaving it as it is` | `session.cpp:166-172` |

**为什么必须这么短**：覆盖期间加载器**不再搜索 `/etc/firmware`**，而 WLAN 固件就在那里
（`WCNSS_qcom_cfg.ini`、`qca6490/amss.bin`，`odin.toml:205-215`）。`odin.toml:203-204` 明确写着：
这些文件不在位时"请求会把内核拖下去"（`amss.bin` 缺失不是加载失败而是内核崩溃）。因此
**在窗口内首次拉起 WiFi（或 WLAN 驱动 SSR 后重请固件）会致命**。窗口长度 = modem PIL 启动时间，
本机实测 ~3 s（§6.20g `modem ONLINE @3s`、§6.20h）。

**残余风险**：若 `RestoreFirmwarePath()` 自身抛错（`Cannot restore the global firmware lookup path`），
knob 可能停在覆盖值。此时 WiFi 首次上电有崩溃风险 → 现场处置：手工
`echo -n '' > /sys/module/firmware_class/parameters/path`（或写回原值）后再用 WiFi；根治是重启 recovery。

---

## 9. 设备专属组件与为什么非它不可

本节逐条回答"为什么非它不可"，而不是"它能用"。**凡属设备专属者，换机必须重新测量或重写。**

| # | 组件 | 是什么 | 为什么不可替代 | 换到别的手机什么会坏 | 参数化？ |
|---|---|---|---|---|---|
| D1 | `modem_loader.ko`（ramdisk `system/bin/`，打包自 `devices/odin/modem_loader.ko`，**v1.1 / 7,592 B**） | 内核模块：在 workqueue 上调 `subsystem_get_with_fwname("modem","modem")`；v1.1 带 `__cfi_check` stub、vermagic 精确匹配 `5.4.259-qgki-…`，**源码已丢失**（strings 逆推）；由 provider `finit_module` 加载（`session.cpp:531`） | odin 的 DT 里 `qcom,mss@8a800000` **没有** `qcom,boot-enabled`；没有 `/sys/kernel/boot_modem`；`/sys/class/remoteproc/` 在 recovery 与系统里都**为空**；`/dev/subsys_modem` 写入全 `EINVAL`；`subsys8/state` 只读（§6.28、§6.30、§6.40）。所以"MSS PIL 启动"只能由内核模块发起 | 有 remoteproc 的机器（AERA 的 peridot/SM8550）用 `state=start` 即可，不需要本模块；有 `qcom,boot-enabled` 的 DT 会自行启动，也不需要在 recovery 里补 | **否**。模块名 `modem_loader` 与搜索目录写死在 `session.cpp:531` 与 `runtime.cpp:291-298` |
| D2 | **单次** `write /dev/ipa "1"` | IPA 驱动写处理里的 `subsystem_get("ipa_fws")` | 平台 unbind/bind `soc:qcom,ipa_fws` **不会**请求固件（§6.24 实测）；adsp_loader 系列全部方向错误（§6.20c/d）；`/dev/ipa` 是唯一已验证的触发（厂商 `ipa_fws.rc` 也用它） | 任何 Qualcomm IPA 平台都是同一机制，但固件文件名与位置不同（peridot 用 `modemfirmware${slot}`） | 部分：触发点是常量，固件路径写死在 `main.rs:984-992` |
| D3 | `/vendor/bin/rmt_storage` + `/vendor/bin/tftp_server` + persist bind | modem 的 EFS 代理与固件二次服务 | 没有它们，modem 上电但 **QMI 服务永不注册**（§6.33 对照 §6.34：加上后 1.4 s 注册）。AERA 自带 `aera-mobile-rmtfs`/`aera-mobile-tftp`，但 odin 没有其所需的 `rmtfs` UIO 设备，所以复用厂商二进制（§6.54 决策 2） | 别的机型要用它自己的 rmtfs/tftp（或 AERA 的版本） | 是（`[modem] helpers = true`），但两个程序路径写死在 `main.rs:1300-1301` |
| D4 | `/vendor/firmware_mnt/image`（modem 固件目录） | modem 分区被 Skyward fstab 挂在这里，含 `modem.mdt` + `modem.b00..b28` | 固件必须**在 modem PIL 启动前**可读，而 init 一开始把 modem 分区 bind 在 `/vendor/firmware`，遮住了 vendor 的 IPA 固件目录——所以顺序是：先 `mount_system_slotselect()`，再放 IPA，再指向 modem 固件 | 别的机型分区名不同（peridot：`modemfirmware${slot}`） | 是（`runtime.hpp:65` 常量），但需重编 |
| D5 | `/sys/bus/msm_subsys/devices/subsys8`（modem 子系统） | 状态/崩溃计数/重启级别的唯一来源；`state` 为大写 `ONLINE`/`OFFLINE`/`OFFLINING` | `/sys/class/remoteproc` 在本机两态都空（§6.40）；`subsys8/state` 是**只读**，只能读不能写 | 子系统编号与路径随 SoC 变（`subsys8`=modem 是 odin 的映射） | 是（`kSubsysModemPath`），需重编 |
| D6 | rmnet 模块集 `rmnet_ctl`/`rmnet_core`/`rmnet_offload`/`rmnet_shs` | 数据面内核模块 | odin **没有** `ipanetm`（AERA 的 dodge/peridot 有），少了模块就建不出 rmnet 链路 | 别的机型模块名不同（`ipanetm`/`rmnet_data`） | **否**，写死在 `session.cpp:478` 与 `odin.toml:24-25` |
| D7 | `IFLA_RMNET_FLAGS` = `0xbc000071`/`0xffffffff` | rmnet 链路的 ingress 标志 | 本机内核头只定义 4 个位（`INGRESS_DEAGGREGATION=1<<0` 等），该值在已定义位上等价于 bit0（`MEMORY.md:167`）；历史上只有这一对在本机实测通过下行 | 换内核/换标志位组合可能让**下行全丢**（打开 bit1 实测下行归零，`MEMORY.md:167`） | **是**（`/tmp/aera-cellular/rmnet-flags`，一行 `"flags mask"` 十六进制） |
| D8 | 接口名 `rmnet_aera` + mux 1 | 业务网卡 | 与 `WDS 0x00a2` 绑定的 mux 必须同名同号（`runtime.cpp:363-372`、`session.cpp:896-904`）；CLI 拨号另用 `rmnet_skyward` 以免抢链路 | 接口名与 mux 号随内核/驱动变；本机实测 `rmnet_aera` 可用 | 名是常量（`runtime.hpp:57`），mux 是常量 |
| D9 | IPA endpoint **1**、pipes **2/20** → DPM 硬件行 `{4,1,2,20}` | 数据通路端点与管道 | 由 `ipa_query 3 / 0x10` 在本机实测得到；与 AERA 参考的取值不同（§6.46 纠正了历史"endpoint=4"的假设） | 别的 SoC/IPA 版本端点不同；取错会让 DPM/WDA 成功但无流量 | **是**（`kIpaEndpoint`/`kIpaPipes1`/`kIpaPipes2`，`runtime.hpp:71-73`），需重编 |
| D10 | 蜂窝默认路由 metric **30000** | 与 WiFi 的 0 拉开距离 | 保证"WiFi 优先、蜂窝兜底"这条交付能力（A7） | 换成别的数值会改变优先级；改成 0 会与 WiFi 抢流量 | **否**，写死在 `session.cpp:1100` |
| D11 | resolver 必须在易失内存 | 防止把 DNS 写进持久分区 | `statfs` 校验 `0x01021994`/`0x858458f6`（tmpfs/ramfs），否则拒绝（`session.cpp:220-224`） | 别的 recovery 若 `/etc` 不是 ramdisk，本设计会**主动放弃**接管 DNS（这是安全选择，不是 bug） | 是（行为由校验决定） |
| D12 | 静态 `aera-cellular-provider` + launcher + `ro.aera.boot` 门禁 | 一个完全静态的 aarch64 ELF（`readelf -d` = "no dynamic section"），由 launcher `setprop ro.aera.boot 1` 后 `exec` | recovery 里厂商守护进程因缺库起不来（`libnetutils.so`/`libhardware_legacy.so` 等，§6.20d）；静态 ELF 绕开动态链接与命名空间问题；`ro.aera.boot` 是"recovery 才启用"的唯一门禁 | 别的机型需要重编（模块名、固件路径、端点都不同），AERA 公共树里**没有 SM8350** 的树（§6.49） | 否（编译期） |
| D13 | 原生 rtnetlink（不用 `ip`） | `Ip()`/`CreateLink()` 直接发 `RTM_*` | 本 recovery **没有** `/sbin`、没有 `ip` applet、没有 `route`/`ping`；历史上 `exec /sbin/busybox ip` 失败就是"Network interface configuration failed"的真因（`MEMORY.md:162`） | 任何 recovery 都通用，不需要参数化 | 否 |
| D14 | `SOCK_SEQPACKET` + `SO_PEERCRED` 的 socket | 进程间命令通道 | `toybox nc -U` 是 `SOCK_STREAM`，无法驱动（`MEMORY.md:162`）；peer uid 校验把非 root 挡在外面 | 通用 | 否 |
| D15 | `/tmp` 必须是 tmpfs | daemon 与状态文件所在地 | `statfs` 校验（`daemon.cpp:139-140`）；`/tmp` 重启即空，所以状态文件天然不会跨靴陈旧 | 通用 | 否 |
| D16 | 以 **`boot_id`** 记录 modem 所有权 | `/tmp/aera-cellular/modem-owner` 内容 = 本靴 boot_id | odin 的 modem 一旦起来就整靴保持 `ONLINE`，所以"所有权"是**靴**的事实而非会话的事实（`runtime.cpp:108-125`） | 通用 | 否 |

---

## 10. 参数化参考

### 10.1 设备配置（`devices/odin/odin.toml`，打包进 ramdisk 的 `skyward/device.toml`）

| 键 | 默认值 | 作用 | 改动后果 |
|---|---|---|---|
| `[modem] reprobe` | `["soc:qcom,ipa_fws"]` | 开机时由 Skyward 复启 IPA 固件子系统 | 加回 `4080000.qcom,mss` 会让 Skyward 自己拉 modem（`main.rs:1006-1063`），与 provider 抢所有权；本机**刻意只留 IPA** |
| `[modem] helpers` | `true` | 起 `rmt_storage`/`tftp_server` + bind persist（S4） | `false` → QMI 服务永不注册 |
| `[modem] auto_dial` | **缺省（不写）** | 若存在，Skyward 自己用该 APN 拨号（`main.rs:1072-1077`） | 写空串 `""` **仍然会拨**（`Some("")`），会拖住 25 s 并阻碍后续服务；`odin.toml:192-196` 说明必须整键省略 |
| `[modules].load` | 含 4 个 rmnet 模块 | 开机预加载 | 删掉会让 provider 首次 connect 时再加载（`Module()` 幂等） |
| `[wlan] firmware` | 6 项（含必需 `qca6490/amss.bin`） | 放 `/etc/firmware` 的 WLAN 固件 | 缺 `amss.bin` **会拖垮内核**（`odin.toml:203-204`） |
| `[wlan] auto` / `remember` | `true` / `true` | 开机自起 WiFi、保存密码 | 与蜂窝无关，但影响 A7/A8 的复现条件 |
| `[[service]] path` | `/system/bin/aera-cellular-launch.sh` | 启动 provider | 删掉 → 无 provider，蜂窝完全不可用 |

### 10.2 provider 运行时旋钮（`/tmp/aera-cellular/`，无需重编）

| 文件 | 内容 | 默认 | 说明 |
|---|---|---|---|
| `rmnet-flags` | 一行两个十六进制 32 位值 `"flags mask"` | `0xbc000071 0xffffffff` | 建链时读取；不可解析则用默认并记 `default, rmnet-flags unparsable`（`runtime.cpp:342-355`） |
| `register-mode-cycle` | 去空白后等于 `1` 才启用 | 关闭 | 注册超时后再做一次 DMS 模式 1→0（`session.cpp:807-845`，**实验性**，默认不动） |
| `modem-owner` | 本靴 `boot_id` | 由 provider 写 | 不要手改 |
| `status.json` | 状态（原子替换写入，`runtime.cpp:56-62`） | 由 provider 写 | 页面与验收的唯一真值 |
| `provider.log` | 日志（0600，只含结构不含 IP/SIM/PIN） | 由 provider 写 | 日志纪律见 `runtime.cpp:68-73` |

> 历史旋钮 `ipa-tolerate-einval`、`ipa-skip-programming` 已**删除**（T56：容忍改为无条件、按 op 限定）。

### 10.3 Skyward 侧常量（需重编才能改）

| 常量 | 值 | 位置 | 用途 |
|---|---|---|---|
| `DEFAULT_APN` | `""` | `ui.rs:1247` | 页面开关不带 APN，由 modem 解析 |
| `SUBSCRIPTION` | `1` | `ui.rs:1251` | 页面默认逻辑订阅号 |
| `CELL_EVERY` | 1 s | `ui.rs:1239` | 状态对账节流 |
| `MUX_ID` | `1` | `cellular.rs:46` | CLI 拨号路径的 mux（与 provider 的 1 一致） |
| `REPLY` / `REGISTER` | 3 s / 45 s | `cellular.rs:23,26` | CLI QMI 应答与注册等待 |
| `open_wait` / `wait_registered` / `wait_attached` | 25 s / 25 s / 15 s | `cellular.rs:1072,1144,1153` | CLI 拨号预算 |
| CLI 路由 metric | `601` | `cellular.rs:697` | CLI 拨号的兜底优先级（交付态不使用） |

### 10.4 必须**逐台实测**、无法推导的值

| 值 | 本机实测 | 怎么测 |
|---|---|---|
| IPA endpoint / pipes | `1` / `2` / `20` | `ipa_query 3`、`ipa_query 0x10`（或读 `provider.log` 的 `IPA endpoint ready (measured a/b/c)`） |
| modem 子系统节点 | `subsys8` | `for s in /sys/bus/msm_subsys/devices/subsys*; do echo $s=$(cat $s/name); done` |
| rmnet 模块名集合 | 4 个，无 `ipanetm` | `ls /vendor/lib/modules` 里筛 `rmnet` |
| `IFLA_RMNET_FLAGS` 可用配对 | `0xbc000071/0xffffffff` | 下行实测：`rmnet_aera.rx_bytes` 增长 + `toybox ping` 成功；换值后同样测 |
| 固件位置 | IPA：`/vendor/firmware/ipa_fws.*`；modem：`/vendor/firmware_mnt/image/modem.*` | `ls` 两处，`cmp` 确认同源 |
| QMI 端口 | 每靴变（NAS/WDS/UIM/DMS/WDA/DPM/MCFG） | `Discover()`（provider 内建；调试用 `qrtr_lookup 0 12`） |
| APN | **不得写死**；本机电信卡解析为 `ctnet` | 空 APN + `provider.log` 的 `APN verdict: valid` |
| 是否需要 persist | 是（modem EFS/RFS） | 去掉 bind 后看 QMI 是否注册（§6.33 对照） |
| restart_level 是否可降 | 可写为 `related`，**不可** pin 成 NONE | `cat …/subsys8/restart_level` 读回；`MEMORY.md:100-103`、§6.20v |
