# Skyward × 小米机型适配 — 自动探测 + 完整功能版提示词（advanced-features，含蜂窝）

> 用途：交给任意具备代码读写能力的模型，按本文完成一款小米/红米机型的 **Skyward recovery 全功能适配**。  
> 用户只需提供 **机型信息 + 插上 ADB**，其余靠探测脚本自动得出结论。  
> **两版分工：** 本文 = **完整功能版（advanced-features）**，覆盖解密 / Root 双链路 / 双槽 / Wi-Fi / 触觉 / 充电 / **蜂窝（cellular）** 等全部功能；  
> 基础 + MIX4 专属范围的简版见 **`ADAPT_PROMPT_FORK_ODIN.md`**（fork 适配版，并行编写）。两版共用同一套探测脚本与决策表，本文在其上扩展高级特性。
> 参考实现：MIX 4（odin），源码树 `F:\DevCache\skyward_new\skyward`（fork `Ruomengsiming/skyward-odin`，origin `kirklin/skyward`，基线 **v0.6.1**），
> 含 `devices/odin/` 与 `docs/FEATURES.md`（功能全集；**注：`docs/FEATURES.md` 内标注的基线 v0.5.2 已过时**，以 `Cargo.toml` `version = "0.6.1"` 为准）。

---

## 角色与目标

你是 Skyward recovery 的机型适配工程师。Skyward 是 Rust 编写的自定义 recovery（上游：`https://github.com/kirklin/skyward`）。

**目标：** 在已解锁 bootloader 的小米/红米 A/B 机型上，交付与 odin 同级的完整功能集——不仅「能进 recovery」，还要 **解密、联网、Root 链路（优先 KernelSU）、充电、触觉、双槽启动** 全部可用。

**成功标准：** 见文末「验收清单」全部通过。

---

## 一、必要条件

| 条件 | 说明 |
|------|------|
| 解锁 bootloader | 可 `fastboot flash` |
| adb + fastboot | Windows/Linux |
| **真机已开机进系统 + 插上 ADB** | 阶段 0 全自动探测的前提 |
| stock `boot.img` | 线刷包 payload 或真机导出；打包底座 |
| 系统 so 快照 | recovery 运行依赖的 `/system` `/vendor` 库 |
| 内核模块 + firmware | 触控、WLAN 等 ko 与固件文件 |
| Rust + cargo-ndk | 与上游 README 相同工具链 |
| 真机可反复刷 boot | 能 `fastboot reboot recovery` 回到 Skyward |

---

## 二、阶段 0 — 自动探测（插上 ADB 即可，用户只需报机型）

把下面的探测脚本在 **系统 adb shell** 下跑一遍（幂等，可重跑）。所有结论从探测结果推导，**不靠机型名硬猜**。

### 2.1 探测脚本（PowerShell，输出到 `probe/`）

```powershell
$S = "7395f737"   # 改成目标机序列号；adb devices 查
New-Item -ItemType Directory -Force probe | Out-Null

# 身份与内核
adb -s $S shell "getprop ro.product.device; getprop ro.product.model; getprop ro.board.platform;
  getprop ro.build.version.release; getprop ro.build.version.sdk;
  getprop ro.build.version.security_patch; getprop ro.build.display.id; uname -r" > probe\01-identity.txt

# 分区表（有没有 recovery 分区 → 决定 recovery_home / 刷写目标）
adb -s $S shell "ls /dev/block/by-name" > probe\02-partitions.txt
adb -s $S shell "ls /vendor/etc/fstab* /odm/etc/fstab* 2>/dev/null" > probe\03-fstab.txt

# ★ 解密路径判定（见第三节）
adb -s $S shell "grep -a -E 'keymint|keymaster|gatekeeper' /vendor/etc/vintf/manifest.xml /system/etc/vintf/manifest.xml 2>/dev/null" > probe\04-vintf-crypto.txt
adb -s $S shell "ls /vendor/bin/hw/ | grep -E 'keymint|keymaster|gatekeeper'" > probe\05-hw-services.txt

# Root 方案判定（见第四节）
adb -s $S shell "uname -r; ls /sys/module/kernelsu 2>/dev/null; which su magisk 2>/dev/null" > probe\06-root.txt

# 触控（模块 load 列表）
adb -s $S shell "ls /vendor/lib/modules/ /odm/lib/modules/ 2>/dev/null; grep -r touch /vendor/etc/modules.dep 2>/dev/null | head" > probe\07-touch.txt

# WLAN（firmware 缺文件会 panic，必须采全）
adb -s $S shell "ls /vendor/bin/hw/wpa_supplicant; ls /vendor/etc/wifi/ 2>/dev/null; ls /vendor/firmware_mnt/image/ 2>/dev/null" > probe\08-wlan.txt

# 触觉
adb -s $S shell "ls -d /sys/class/*haptic* /sys/bus/i2c/drivers/*haptic* 2>/dev/null; find /sys -name f0 -path '*haptic*' 2>/dev/null | head" > probe\09-haptics.txt

# 充电
adb -s $S shell "ls /sys/class/power_supply/; find /sys -name input_current_limit 2>/dev/null | head" > probe\10-charging.txt

# 解密服务的 .rc（keymaster/gatekeeper 怎么起的）
adb -s $S shell "grep -rl -E 'keymaster|gatekeeper' /vendor/etc/init/ /system/etc/init/ 2>/dev/null" > probe\11-service-rc.txt

# 系统槽与 super
adb -s $S shell "ls /dev/block/by-name/ | grep -E 'super|system|boot|misc|metadata'" > probe\12-key-partitions.txt

# ★ 蜂窝（cellular）：modem 数据面判定（见第五节 G）
adb -s $S shell "getprop ro.boot.modem; getprop persist.vendor.radio.modem_type; getprop ro.telephony.default_network" > probe\13-cellular-getprop.txt
adb -s $S shell "ls /dev/block/by-name/ | grep -iE 'modem|mcfg|persist'" > probe\14-cellular-partitions.txt
adb -s $S shell "ls /vendor/firmware_mnt/image/ 2>/dev/null | grep -iE 'modem|mcfg'" > probe\15-cellular-firmware.txt
adb -s $S shell "cat /sys/bus/msm_subsys/devices/subsys8/state 2>/dev/null; echo 1 > /sys/kernel/boot_adsp/boot 2>/dev/null" > probe\16-cellular-modem.txt
adb -s $S shell "lsmod | grep -E 'rmnet|ipa'" > probe\17-cellular-lsmod.txt
```

### 2.2 探测结果 → 自动决策表

| 探测项 | 看什么 | 结论 / 动作 |
|--------|--------|-------------|
| `04/05` 含 `keymint.IKeyMintDevice` | vintf 或 hw 目录 | **解密走官方默认（KeyMint AIDL）**，无需 HIDL 适配 |
| `04/05` 只有 `keymaster@4.1` | 同上 | **解密需额外 HIDL 适配**（照抄 odin，见第三节） |
| `02` 无 `recovery` 分区 | 分区表 | recovery-as-boot：刷 `boot_b`，`recovery_home()="boot"` |
| `02` 有 `recovery_a/b` | 分区表 | 刷 recovery 分区，`recovery_home()` 用默认 |
| `uname -r` 内核 ≥ 5.10 且 GKI 系 | `06` | **Root 优先 KernelSU**（见第四节） |
| `uname -r` 为 5.4/4.19/厂商魔改 | `06` | **Root 用 Magisk**（odin 同款双链路） |
| `03` 只有 `fstab.default` | fstab 列表 | 打包/代码需支持 `fstab.default`（odin 已有） |
| `08` firmware 文件列表 | WLAN | 全部拷入 toml `[wlan] firmware`，**`amss.bin` 必需** |
| `09` 有 AW8697 等 | haptics | 配 `gain`/`vmax`/`f0`；无则用默认包络 |
| `10` 有 `input_current_limit` | charging | 配充电修复写入点（约 500000µA） |
| `16` 见 `subsys8` 且 `17` 有 `rmnet_ctl` | modem sysfs + lsmod | **照抄 odin rmnet 配置 + `auto_dial`**（见第五节 G）；`16` 为 `OFFLINE` → 先 `echo 1 > /sys/kernel/boot_adsp/boot` 触发 |

**产出物：** `probe/*.txt` + 按上表填好的 `devices/<codename>.toml` + 一份决策记录（解密路径 / Root 方案 / 刷写目标）。

---

## 三、解密路径判定与分界（官方默认方式从哪代失效）

### 3.1 结论（高通平台）

Skyward 上游**只实现了 KeyMint AIDL**（`crates/skyward-crypto/src/keymint.rs`，服务名 `android.hardware.security.keymint.IKeyMintDevice/default`）。本仓库为 odin 增加了 `keymaster_hidl.rs` 回退，运行时由 `keyservice.rs::open()` 自动二选一：vintf 里声明了 KeyMint → 走新路；否则 → 走 HIDL 老路。

按高通代际与小米出厂系统：

| 分界 | 机型代 | 平台 / 出厂系统 | vendor 密钥 HAL | 官方默认能否用 |
|------|--------|-----------------|-----------------|----------------|
| **第一代可用** | 小米 13 系列、REDMI K60 Pro（2022 底） | SM8550（8 Gen 2）/ Android 13 起 | **KeyMint AIDL** | ✅ 直接可用 |
| **需要额外适配** | 小米 12 系列及**更早**（含 MIX 4 / 小米 11 / 888 系） | SM8450、SM8350 及更早 / Android 11–12 出厂 | **Keymaster 4.1 HIDL** | ❌ 必须加 HIDL 适配 |

- 升级系统不改变结论：**vendor 分区不动**，小米 12 刷到 Android 14 仍是 HIDL。
- 联发科机型不在上表内，**一律以 2.1 探测为准**。
- 记法：**「小米13 / K60 Pro 是分水岭」——往前（含 MIX 4）要额外适配，往后官方默认可用。**

### 3.2 探测命令（判定用）

```sh
adb shell "grep -a keymint /vendor/etc/vintf/manifest.xml"     # 有输出 → KeyMint
adb shell "ls /vendor/bin/hw/ | grep -E 'keymint|keymaster'"   # 看实际二进制
```

### 3.3 若判定为 HIDL — 需要的额外适配（odin 全套，照抄即可）

1. **`keymaster_hidl.rs`**（HIDL 4.1 客户端：generate/getChar/begin/upgrade/exportKey；参数布局按该机 TA 对齐）
2. **`keyservice.rs` 自动回退**：KeyMint 未声明 → `KeymasterHidl::open(hardware)`
3. **gatekeeper 服务**：`odin.toml` 加 `android.hardware.gatekeeper@1.0-service-qti`；`gatekeeper.rs` 在 AIDL 目录缺失时回退 HIDL 分支
4. **RPMB 节点权限**：`odin.toml` `[[owners]]` 把 `/dev/0:0:0:*`、`/dev/ufs-bsg0` 交给 `system:drmrpc 0660`——否则 TA 读不了 key-id 列表，`begin` 报 -33/-8（odin 根因）
5. **`RECOVERY_PATCH`**：`adopt_installed_version` 把两个 `*security_patch` 属性设为 `2099-12-31`（照抄 TWRP）；**这两个属性必须存在**，否则 keymaster HAL `WaitForPropertyCreation` 卡死不注册
6. **`fstab.default`**：`skyward-block` 支持该路径（上游只认 `fstab.qcom`）
7. **metadata key 升级链**：`-62 KEY_REQUIRES_UPGRADE` → `upgradeKey` → 续期 blob 写回；`strip_km_prefix` 剥 `pKMblob\0` 后 `exportKey(RAW=3)` 拿 68 字节临时键
8. **CE 解密**：`stretching` 接受 `none`（synthetic password）或 `password`；scrypt 拒绝

> HIDL 路径是 odin 攻坚 25 轮的成果，**新机型判定为 HIDL 时优先整包照抄 odin，再按该机 TA 报错微调**。

---

## 四、Root 方案选型 — 支持 KernelSU 的尽量用 KSU

### 4.1 决策树

```text
uname -r
├─ 内核 ≥ 5.10 且为 GKI 系（形如 5.10.x / 5.15.x / 6.1.x / 6.6.x-androidXX-…）
│    → 【优先 KernelSU】装 KernelSU 管理器确认显示 Not installed（非 Unsupported）
│    → 刷 KSU 内核（GKI boot 镜像）到系统槽 boot；管理器内激活
│    → skyward_slot 切槽模块按 KSU 模块格式放置（KSU 兼容 post-fs-data.sh / service.sh，需真机验证）
│
├─ 内核 5.4 / 4.19 / 厂商魔改 QGKI（如 MIX 4 的 5.4.259-qgki）
│    → 【官方 KSU 不可用】→ Magisk（odin 双链路全套）
│    → 除非愿意自编内核集成 KSU（超出本文范围，标记为可选）
│
└─ 不确定 → 以 KernelSU 管理器显示为准：Not installed=可用，Unsupported=回退 Magisk
```

### 4.2 官方已适配机型的 KSU 情况（参考）

上游 `devices/` 共 22 款（+ odin）。全部为 **Android 13+ 出厂的高通旗舰（SM8550 及之后）**，内核 5.15/6.1/6.6 GKI 系：

| 代号 | 机型 | 内核代际 | 官方 KSU |
|------|------|----------|----------|
| socrates | REDMI K60 Pro | 5.15 | ✅ |
| fuxi / nuwa / ishtar | 小米 13 / 13 Pro / 13 Ultra | 5.15 | ✅ |
| houji / shennong / aurora | 小米 14 / 14 Pro / 14 Ultra | 5.15 | ✅ |
| dada / haotian / xuanyuan | 小米 15 / 15 Pro / 15 Ultra | 6.1 系 | ✅ |
| zorn / miro | REDMI K80 / K80 Pro | 5.15–6.1 | ✅ |
| pudding / pandora / popsicle / byron | 小米 17 全系 | 6.6 系 | ✅ |
| nezha | 小米 17 Ultra | 6.6 系 | ✅ |
| annibale / myron / warsaw | REDMI K90 全系 | 6.6 系 | ✅ |
| athens / songyuan | REDMI K100 Pro / Pro Max | 6.6+ | ✅ |
| **odin** | **MIX 4** | **5.4 QGKI** | **❌ 只能 Magisk** |

> 具体内核版本一律以真机 `uname -r` 为准；上表是代际参考。**除 odin 外，官方机型按本表默认推荐 KSU。**

### 4.3 KSU 与 Magisk 双链路的关系（约束）

| 事项 | 说明 |
|------|------|
| Skyward 内置一键安装/卸载 | **Magisk 专用**（`magisk.rs` 双通道、`magisk.db` 预授权）；KSU 设备不走这个入口 |
| `skyward_slot` 切槽模块 | 模块格式 KSU 兼容，**放置后需真机验证** `reboot,recovery` 自动切槽 |
| KSU 与 Magisk 互斥 | 两套 root 框架不能并存；选定一方后另一方卸干净 |
| 回退条件 | KSU 管理器显示 Unsupported、或切槽模块在 KSU 下不生效 → 整链回退 Magisk（odin 方案原样可用） |
| 双槽布局不变 | boot_a=系统(+KSU 或 +Magisk)，boot_b=Skyward；红线仍只写 boot_b（装/卸 root 写 boot_a 是明确例外） |

---

## 五、必须实现的功能点（与 odin 同级）

下列每一条都是「适配完成」的一部分；只做到「能开机进 UI」不算完成。

### A. Recovery 核心

| # | 功能 | 关键实现点 |
|---|------|------------|
| A1 | **DE 解密** | 按第三节判定走 KeyMint 或 HIDL；挂 metadata 加密的 /data |
| A2 | **CE 解密** | gatekeeper + 凭据文件；每次开机重新输 PIN |
| A3 | 文件管理 | 浏览/复制/移动/删除/重命名/权限 |
| A4 | 终端 | recovery 内 root shell |
| A5 | 备份/恢复 | 分区与 data → 内部存储或 U 盘 |
| A6 | 挂载/卸载 | super 逻辑分区等 |
| A7 | fsck / relabel | 文件系统检查、SELinux 标签 |
| A8 | 擦除 | 分区级清除 + 滑动确认 |
| A9 | **安装：OTA / zip / 镜像 / 双系统 / sideload** | 镜像按内容识别分区；sparse 展开 |
| A10 | **系统更新** | 非当前槽安装 + snapshot 合并 |
| A11 | **Skyward 自更新** | GitHub zip → 校验 codename → 写入含 Skyward 的槽；**不写系统槽** |
| A12 | 槽位页 / 双系统页 | 查看切换槽；第二系统安装/切换/卸载 |
| A13 | **keep_recovery** | 系统 OTA 后把 Skyward 写回被覆盖的槽 |

### B. 双槽启动（无独立 recovery 分区时）

| # | 功能 | 关键实现点 |
|---|------|------------|
| B1 | **已装 root** | boot_a=系统+root，boot_b=Skyward；默认 active=A |
| B2 | **卸 root 后** | **两槽都写 Skyward**；备份 stock 到 `/data/skyward/system-boot.img`；默认 active=A |
| B3 | **`skyward_slot` 模块** | 装 root 时自动写入；系统里 `reboot,recovery` → `set_active(B)`（KSU 下需验证） |
| B4 | **`start_system`** | Skyward 重启到系统时切到系统槽 |
| B5 | recovery 启动钉槽 | `set_active(当前)` + `mark_successful` |
| B6 | `recovery_home()` | 有 `recovery_a/b` 用 recovery，否则用 **boot**（upgrade/keep 必须用） |

### C. Root 全链路（按第四节选型）

| # | 功能 | 关键实现点 |
|---|------|------------|
| C1 | **KSU 路径（优先）** | GKI 机型：刷 KSU 内核 + 管理器激活；`skyward_slot` 兼容放置 |
| C2 | **Magisk 双通道（回退/非 GKI）** | 稳定版 + Alpha；UI 滑动确认 + CLI `--install` / `--install-alpha` |
| C3 | **一键卸载换链路** | 还原 stock → 两槽 Skyward → 清 root 数据 → `set_active(A)` |
| C4 | **shell 预授权（Magisk）** | 种子 `magisk.db`：uid 2000/10149 `policy=2`；KSU 用其自带 superuser 配置 |
| C5 | 模块管理 | 列表/启停/标记删除（KSU 用管理器；Magisk 用 Skyward 页） |
| C6 | 检查更新 | 未连网自动跳 Wi-Fi 页 |

### D. 网络 / 升级路径

| # | 功能 | 关键实现点 |
|---|------|------------|
| D1 | Wi-Fi | 扫描/连接/保存密码（persist）；隐藏网 auto-join；CLI `recovery wlan` |
| D2 | **recovery_home 升级路径** | 在线更新只写「已含 Skyward 的槽」；recovery-as-boot **绝不写系统槽**；OTA 后写回非 next 槽 |
| D3 | DNS 共享 | CLI 连接后 DNS 落盘；UI 检查更新可读；离线跳 Wi-Fi |

### E. 触觉 / 充电

| # | 功能 | 关键实现点 |
|---|------|------------|
| E1 | **50ms 点击** | 快起→平台→慢收，峰值归一化；AW8697 `gain`/`vmax` |
| E2 | 无级强度 | `scale_samples=true`；`lightest≈0.2`~`strongest=1.0` |
| E3 | **充电修复** | 写 USB `input_current_limit`（如 500000µA），启动时 + 3s 后各一次 |

### F. UI / 工程

| # | 功能 | 关键实现点 |
|---|------|------------|
| F1 | 滑动确认 | 安装/卸载/擦除等危险操作 |
| F2 | 15 语文案 | Root 双通道、卸载、Wi-Fi 跳转等 |
| F3 | 分栏侧栏 | 宽屏；Root 页归 Advanced |
| F4 | 适配包结构 | `devices/<codename>/`：toml + root 工具 + pack 脚本 + README |

### G. 蜂窝网络（cellular）

| # | 功能 | 关键实现点 |
|---|------|------------|
| G1 | **rmnet 模块与 IPA 端点** | `[modules].load = ["rmnet_ctl","rmnet_core","rmnet_shs","rmnet_offload"]`（**无 `ipanetm`**）；`[modem] reprobe = ["4080000.qcom,mss","soc:qcom,ipa_fws"]`；firmware `/vendor/firmware_mnt/image`（确认 `modem.mdt`） |
| G2 | **auto_dial + device.toml** | `[modem] auto_dial = "ctnet"`；设备配置落在 ramdisk `skyward/device.toml`（打包 `--config` 写入，**非 `/system/etc`**）；禁用 auto_dial 用打包 `--config` 工作副本覆盖，**不改仓库** |
| G3 | **AERA provider（可选替代）** | 静态 aarch64 ELF（无动态段）；CLI：无参=守护进程（socket 服务器）、`--probe`、`connect <apn> <sub>`、`disconnect`、`--nr-report`；启动**不需要 init rc**，一个 launcher shell 脚本即可；源码在 `mobile_data_odin\aera-cellular-provider` |
| G4 | **拨号状态机** | IPA `endpoint[1]=1, pipes[1]=2, pipes[2]=20` → DPM `{4,1,2,20}`；QMI 端口**每次开机漂移** → 全扫 `qrtr_lookup 0 12`；QMI 回复带 1 字节 pad |
| G5 | **已知硬墙（诚实声明）** | 调制解调器开机即 ONLINE（subsys8，`/sys/bus/msm_subsys/devices/subsys8/state` 只读 OFFLINE/ONLINE）、读到 SIM、但停在 `SEARCHING CDMA_1X_EVDO`，**PS 永不附着（无 IP）**。已穷尽 UIM 0x38/0x39、NAS 0x44/0x33、PDC 0x23/0x27→0x11、QMI_CTL、MCFG 0xffe4、`mcfg_autoselect_by_uim`、DMS 0x10→0x39、WDS 0x80/0x8a→0x47。**真正杠杆（超出 recovery 范围）是 QMI PDC 0x50 + mcfg 运营商 MBN 加载**。AERA 端口/打包修的是**拨号状态机（endpoint=1、pipes=2/20、IPA 顺序）**，**不加载运营商 MBN/PDC，不能保证打破硬墙** |

> **诚实边界**：G1/G2 只保证「照抄 odin 后 rmnet 数据面能起」；G3/G4 修的是拨号状态机，**均不加载运营商 MBN/PDC**。若真机仍停在 `SEARCHING CDMA_1X_EVDO`（odin 实测：内核 `5.4.259-g8cc268997371`，QGKI 5.4 非 GKI），按 G5 如实记录，**不算蜂窝失败**——打破硬墙需 QMI PDC 0x50 + mcfg MBN，超出 recovery 适配范围。

---

## 六、关键步骤（执行顺序）

### 阶段 1 — 自动探测
1. 用户报机型 + 插 ADB → 跑第 2.1 节脚本  
2. 按 2.2 决策表得出：解密路径 / Root 方案 / 刷写目标  
3. 从 `odin.toml` 复制出 `devices/<codename>.toml`，按探测结果改字段  

### 阶段 2 — 构建
```bash
cargo ndk -t arm64-v8a -P 30 build --release -p skyward
RUSTFLAGS=-C target-feature=+crt-static cargo ndk -t arm64-v8a --platform 30 \
  build --release -p skyward-system-init --target-dir target/system-init
python devices/<codename>/pack/build.py   # --stock --binary --system-init --config --libs-dir ...
```

### 阶段 3 — 首次刷入（必须 fastboot）
```bash
fastboot flash boot_b out/skyward-<codename>.img   # 无 recovery 分区时；有则刷 recovery
fastboot set_active b
fastboot reboot recovery
```

### 阶段 4 — 功能联调（按依赖顺序）
1. UI/触控/显示  
2. **DE 解密**（按第三节路径）→ 挂 /data，读文件  
3. **CE 解密**（输锁屏 PIN）  
4. Root 链路（KSU 或 Magisk，按第四节）→ 系统 root + 切槽回 recovery  
5. Wi-Fi 连接 + 保存密码  
6. **蜂窝（cellular）**：配置 rmnet + `auto_dial` → `connect` → 看 subsys8 `state` 与附着结果（停在 `SEARCHING` 则如实记录，见 G5）  
7. 充电（`current_now` 为负）  
8. 触觉（有感、可调）  
9. 卸载 → 两槽 Skyward → 再装回日常链路  
10. 系统 OTA + keep_recovery（可选但建议）  
11. Skyward 自更新检查（可选）

### 阶段 5 — 收尾
- 上游 `git fetch && merge`；冲突见 `docs/CHANGES.md`  
- `devices/<codename>/README.md` 记 stock/libs 路径、探测输出与坑  
- 构建产物不进 git  

---

## 七、设计约定（必须遵守）

| 约定 | 原因 |
|------|------|
| recovery 写 `boot_b`（有 recovery 分区则写 recovery） | 不盖系统 |
| root 装/卸才写系统槽 boot | 明确例外 |
| **Root 选型先探测内核：GKI 5.10+ 优先 KSU，否则 Magisk** | 用户要求；KSU 管理器显示为准 |
| 不 wipe / 不 lock / 不 erase 用户数据 | 红线 |
| 系统数据 super A/B 共用 | boot 只换内核+ramdisk |
| 无 recovery 分区 → `recovery_home()="boot"` | 上游写死 recovery 会失败 |
| 卸 root → **两槽都 Skyward** | erofs 只读，无 root 无法切槽 |
| 装 root → 自动写 `skyward_slot` | 系统侧唯一可靠切槽钩子（KSU 下需验证） |
| Magisk → 种子 `magisk.db` 授权 shell | 免弹窗 |
| **解密路径以 vintf 探测为准，不按机型硬编码** | 升级系统不改 vendor；联发科无代际表 |
| UI 持有 Wi-Fi 时禁止 `recovery wlan` | 双 Worker 拆连接 |
| upgrade/keep 绝不写「系统正在用的 boot」 | 否则盖掉 root/新系统 |
| HIDL 机型：RPMB `[[owners]]`、`RECOVERY_PATCH` 属性必须配 | odin 根因（-33 / HAL 卡死） |
| **蜂窝适配 = 照抄 odin rmnet 配置；AERA provider 是可选替代，不加载运营商 MBN/PDC，无法承诺打破硬墙** | 蜂窝在 recovery 内有结构性硬墙（PS 不附着）；诚实声明，不虚构承诺 |

---

## 八、参考文件地图

| 路径 | 用途 |
|------|------|
| `devices/odin/odin.toml` | 设备描述范本（含 HIDL/owners/wlan 全套 + **rmnet/reprobe/auto_dial 段**） |
| `devices/odin/libs/` | 系统 so 快照（解密 + Wi-Fi 依赖，AOSP 许可，随仓库自带） |
| `devices/odin/pack/{build,odin_pack}.py` | 打包 |
| `devices/odin/magisk{,-alpha}/` | Magisk 工具 + `magisk.db.template` |
| `crates/skyward-crypto/src/keymint.rs` | **官方默认解密（KeyMint AIDL）** |
| `crates/skyward-crypto/src/keymaster_hidl.rs` | **HIDL 回退（odin 新增，老机型必需）** |
| `crates/skyward-crypto/src/keyservice.rs` | KeyMint/HIDL 自动二选一 |
| `crates/skyward/src/magisk.rs` | Magisk 双链路装/卸 |
| `crates/skyward-install/src/{image,upgrade,keep}.rs` | recovery_home / 升级 / OTA 保留 |
| `crates/skyward/src/{haptics,waveform,wlan}.rs` | 触觉 / Wi-Fi+DNS |
| `mobile_data_odin/` | **AERA 蜂窝 provider（可选替代方案）端口**；静态 ELF + launcher 脚本 |
| `docs/FEATURES.md` | **功能全集（母本，含蜂窝条目）** |
| `docs/CHANGES.md` | 相对上游改动清单 |
| `docs/ADAPTATION.md` | 适配步骤摘要 |

---

## 九、验收清单（全部通过才算完成）

- [ ] 阶段 0 探测输出齐全（`probe/*.txt`），决策记录写明解密路径与 Root 方案  
- [ ] `fastboot reboot recovery` 进入 Skyward（首刷后）  
- [ ] DE：挂载 /data，能列目录  
- [ ] CE：输 PIN 后能读用户文件  
- [ ] 触控滑动、点击正常  
- [ ] Wi-Fi 扫描并连接；密码持久化  
- [ ] （可选/预期受限）recovery 内蜂窝能起 rmnet 数据面；已知硬墙为 **PS 不附着**，若只到 `SEARCHING CDMA_1X_EVDO` 则如实记录，**不算失败**（见 G5）  
- [ ] 插线充电：`current_now` 为负  
- [ ] 震动有感，强度滑条 0.2–1.0 连续  
- [ ] **Root：GKI 机已装 KSU（管理器非 Unsupported）或非 GKI 机已装 Magisk；系统能 root**  
- [ ] `skyward_slot` 在模块列表里；系统 `reboot recovery` → 回到 Skyward（无电脑）  
- [ ] 卸载 → 两槽 Skyward，默认开机进 Skyward；再装回 → 日常链路恢复  
- [ ] 检查更新：未连网跳 Wi-Fi；连网出结果  
- [ ] （可选）系统 OTA 后 Skyward 仍在  

---

## 十、Token 预估

| 场景 | 约 Token |
|------|----------|
| 探测 + TOML + 打包，不真机排错 | **30k – 60k** |
| 有 odin 模板，KeyMint 机型换路径 | **80k – 150k** |
| **按本文清单做完整功能适配** | **150k – 250k** |
| HIDL 老机型解密攻坚（照抄 odin 后微调） | **200k – 400k** |
| 解密/WLAN/充电反复失败 | **300k – 500k+** |
| 从零、无参考、逆向 HAL | **500k+** |

单轮 128k–200k 窗口通常装不下全程 → **多轮对话**；每轮保留「已改文件清单 + 真机报错原文 + probe 输出」。

---

## 十一、给执行模型的输出要求

每个阶段结束时输出：

1. **探测与决策**（解密路径 / Root 方案 / 刷写目标，附关键探测行原文）  
2. **改动文件**（路径 + 一行说明）  
3. **真机命令与原文输出**（getprop / dmesg / 刷入日志）  
4. **验收清单勾选情况**  
5. **未决问题**（缺哪个 so / sysfs / 哪次 panic）  
6. **下一步唯一动作**（一次只推进一件事）  

失败时必须贴 **完整内核或崩溃日志**，禁止只写「起不来」。
