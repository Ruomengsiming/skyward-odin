# Skyward × MIX 4（odin）— fork 适配版提示词

> **副标题 / 范围声明：** 本版**只在 fork `Ruomengsiming/skyward-odin` 的上游源码**（`F:\DevCache\skyward_new\skyward`，基线 **v0.6.1**）上做 **MIX 4（codename odin）** 适配。
> 范围= **基础功能 + MIX4 专属**：解密（DE/CE）、Magisk root、双槽启动、触觉、充电、UI。
> **明确不含高级特性：** ❌ 蜂窝网络（cellular / rmnet / 调制解调器数据面）　❌ KernelSU 高级 Root　❌ Wi-Fi 深度适配（联网仅走「Wi-Fi 简版说明」）　❌ Skyward 自更新 / 在线升级。
> 这些高级特性见完整功能版 **`ADAPT_PROMPT.md`**（advanced-features，含蜂窝）。**两版共用同一套探测与决策结论，本版只做收窄。**
>
> 参考实现：小米 MIX 4（odin），fork `Ruomengsiming/skyward-odin`（origin `kirklin/skyward`），源码树 `F:\DevCache\skyward_new\skyward`。
> 基线 **v0.6.1**（以 `Cargo.toml` `version = "0.6.1"` 为准；**`docs/FEATURES.md` 内标注的 v0.5.2 已过时**）。

---

## 角色与目标

你是 Skyward recovery 的机型适配工程师。Skyward 是 Rust 编写的自定义 recovery（上游：`https://github.com/kirklin/skyward`），本任务在 **fork 源码**上只做 MIX 4（odin）适配。

**目标：** 在已解锁 bootloader 的小米 MIX 4 上，交付「基础 + MIX4 专属」的功能集——**解密 DE/CE、Magisk root、双槽启动、触觉、充电、UI** 全部可用。

**成功标准：** 见文末「九、验收清单」全部通过。

---

## 一、必要条件

| 条件 | 说明 |
|------|------|
| 解锁 bootloader | 可 `fastboot flash` |
| adb + fastboot | Windows/Linux |
| **真机已开机进系统 + 插上 ADB** | 阶段 0 探测的前提 |
| stock `boot.img` | 线刷包 payload 或真机导出；打包底座 |
| 系统 so 快照 | recovery 运行依赖的 `/system` `/vendor` 库（解密 + 触控） |
| 内核模块 + firmware | 触控、充电等 ko 与固件文件 |
| Rust + cargo-ndk | 与上游 README 相同工具链 |
| 真机可反复刷 boot | 能 `fastboot reboot recovery` 回到 Skyward |

---

## 二、阶段 0 — 探测（精简版，插上 ADB 即可）

把下面的探测脚本在 **系统 adb shell** 下跑一遍（幂等，可重跑）。所有结论从探测结果推导，**不靠机型名硬猜**。输出到 `probe/`。

### 2.1 探测脚本（PowerShell）

```powershell
$S = "7395f737"   # 改成 MIX 4 序列号；adb devices 查
New-Item -ItemType Directory -Force probe | Out-Null

# 身份与内核
adb -s $S shell "getprop ro.product.device; getprop ro.product.model; getprop ro.board.platform;
  getprop ro.build.version.release; getprop ro.build.version.sdk;
  getprop ro.build.version.security_patch; getprop ro.build.display.id; uname -r" > probe\01-identity.txt

# 分区表（无 recovery 分区 → recovery-as-boot，刷 boot_b）
adb -s $S shell "ls /dev/block/by-name" > probe\02-partitions.txt
adb -s $S shell "ls /vendor/etc/fstab* /odm/etc/fstab* 2>/dev/null" > probe\03-fstab.txt

# ★ 解密路径判定（见第三节）：HIDL or KeyMint
adb -s $S shell "grep -a -E 'keymint|keymaster|gatekeeper' /vendor/etc/vintf/manifest.xml /system/etc/vintf/manifest.xml 2>/dev/null" > probe\04-vintf-crypto.txt
adb -s $S shell "ls /vendor/bin/hw/ | grep -E 'keymint|keymaster|gatekeeper'" > probe\05-hw-services.txt

# Root 方案判定（见第四节）：odin 是 QGKI 5.4 → 只能 Magisk
adb -s $S shell "uname -r; ls /sys/module/kernelsu 2>/dev/null; which su magisk 2>/dev/null" > probe\06-root.txt

# 触控（模块 load 列表）
adb -s $S shell "ls /vendor/lib/modules/ /odm/lib/modules/ 2>/dev/null; grep -r touch /vendor/etc/modules.dep 2>/dev/null | head" > probe\07-touch.txt

# 触觉（AW8697 → f0 路径）
adb -s $S shell "ls -d /sys/bus/i2c/drivers/*haptic* 2>/dev/null; find /sys -name f0 -path '*haptic*' 2>/dev/null | head" > probe\08-haptics.txt

# 充电（input_current_limit 写入点）
adb -s $S shell "ls /sys/class/power_supply/; find /sys -name input_current_limit 2>/dev/null | head" > probe\09-charging.txt

# 解密服务的 .rc（keymaster/gatekeeper 怎么起的）
adb -s $S shell "grep -rl -E 'keymaster|gatekeeper' /vendor/etc/init/ /system/etc/init/ 2>/dev/null" > probe\10-service-rc.txt

# 槽位与 super（boot / misc / metadata）
adb -s $S shell "ls /dev/block/by-name/ | grep -E 'super|system|boot|misc|metadata'" > probe\11-key-partitions.txt
```

### 2.2 探测结果 → 决策表（MIX 4 / odin 判定）

| 探测项 | 看什么 | 结论 / 动作 |
|--------|--------|-------------|
| `04/05` 只有 `keymaster@4.1` | vintf 或 hw 目录 | **解密走 HIDL 回退**（照抄 odin，见第三节） |
| `04/05` 含 `keymint.IKeyMintDevice` | 同上 | 官方默认 KeyMint（本机**不应出现**，出现则按完整版处理） |
| `02` 无 `recovery` 分区 | 分区表 | **recovery-as-boot**：刷 `boot_b`，`recovery_home()="boot"` |
| `uname -r` = `5.4.259-g8cc268997371`（QGKI 5.4） | `06` | **Root 只能 Magisk**（KSU 官方不可用，见第四节） |
| `03` 只有 `fstab.default` | fstab 列表 | 代码侧已支持 `fstab.default`（`skyward-block/src/fstab.rs`） |
| `08` 有 `aw8697` 的 `f0` | haptics | 配 `resonance`/`scale_samples`/`strength`（odin 已有） |
| `09` 有 `input_current_limit` | charging | 配充电修复写入点（odin `input_current_limit = 500000`） |

**产出物：** `probe/*.txt` + `devices/odin/odin.toml`（沿用，按探测结果核对）+ 一份决策记录（解密路径 / Root 方案 / 刷写目标 = boot_b）。

---

## 三、解密路径 — HIDL 判定 + odin 全套照抄清单

### 3.1 结论（MIX 4 / odin）

MIX 4（SM8350，Android 11–12 出厂）vendor 是 **Keymaster 4.1 HIDL**，**官方默认 KeyMint AIDL 不可用**，必须走 HIDL 回退。

Skyward 上游**只实现了 KeyMint AIDL**（`crates/skyward-crypto/src/keymint.rs`）。fork 为 odin 新增 `keymaster_hidl.rs`（HIDL 4.1 客户端），`keyservice.rs::open(binder, hardware)` **自动二选一**：vintf 声明 KeyMint → 走新路（`KeyMint::from_device`）；否则 → 走 HIDL 老路（`KeymasterHidl::open(hardware)`）。（`keyservice.rs:25-33`）

> 记法：**「小米13 / K60 Pro 是分水岭」——往前（含 MIX 4）要额外 HIDL 适配，往后官方默认可用。** 升级系统不改 vendor，结论不变。

### 3.2 探测命令（判定用）

```sh
adb shell "grep -a keymint /vendor/etc/vintf/manifest.xml"     # 有输出 → KeyMint（本机不应有）
adb shell "ls /vendor/bin/hw/ | grep -E 'keymint|keymaster'"   # 本机应只有 keymaster@4.1 系
```

### 3.3 HIDL 机型 — odin 全套照抄清单（MIX 4 必需，缺一不可）

1. **`keymaster_hidl.rs`**（HIDL 4.1 客户端：`generate` / `getChar` / `begin` / `upgrade` / `exportKey`；参数布局按该机 TA 对齐）— fork 已有，直接沿用
2. **`keyservice.rs` 自动回退**：KeyMint 未声明 → `KeymasterHidl::open(hardware)`（已有）
3. **gatekeeper 服务**：`odin.toml` 加 `[[service]] path = "/vendor/bin/hw/android.hardware.gatekeeper@1.0-service-qti"`，`ready_hardware_service = "android.hardware.gatekeeper@1.0::IGatekeeper/default"`（AIDL 目录本机不运行，走硬件驱动老路）
4. **RPMB / QSEE 节点权限**：`odin.toml` `[[owners]]` 把 `/dev/qseecom`、`/dev/ion` 与 **`/dev/0:0:0:49456`、`/dev/0:0:0:49476`、`/dev/0:0:0:49488`、`/dev/ufs-bsg0`** 交给 `system:drmrpc 0660`——否则 TA 读不到 key-id 列表，`begin` 报 **-33 / -8**（odin 根因）。新机型按 `/dev/block/by-name` 实测节点名填
5. **`RECOVERY_PATCH`**：`main.rs` 里 `const RECOVERY_PATCH: &str = "2099-12-31"`（`main.rs:1382`），启动时把 `ro.build.version.security_patch`、`ro.vendor.build.security_patch` 等补丁级别属性设为它（`main.rs:1365-1392`）；**这些属性必须存在**，否则 keymaster HAL `WaitForPropertyCreation` 卡死不注册
6. **`fstab.default`**：`skyward-block/src/fstab.rs` 已支持 `/vendor/etc/fstab.default`、`/odm/etc/fstab.default`（上游只认 `fstab.qcom`）
7. **metadata key 升级链**：`keymaster_hidl.rs` `const KEY_REQUIRES_UPGRADE: i32 = -62`；`export_key(3, ...)` 失败且返回 **-62** → `upgrade()` 续期 blob → 再 `export_key`；`strip_km_prefix` 剥 `pKMblob\0` 前缀后 `exportKey(RAW=3)` 拿 68 字节临时键
8. **CE 解密**：`stretching` 接受 `none`（synthetic password）或 `password`；scrypt 拒绝

> HIDL 路径是 odin 攻坚 25 轮的成果。**新机型判定为 HIDL 时优先整包照抄 odin，再按该机 TA 报错微调。**

---

## 四、Root — 只能 Magisk（双链路）

### 4.1 原因（为什么不用 KernelSU）

MIX 4 内核为 **`5.4.259-g8cc268997371`，QGKI 5.4**，**非 GKI**（非 5.10+ 通用内核），**KernelSU 官方不支持**（需要 GKI 内核或自编内核集成）。本版范围不引入自编内核 → **决策：直接 Magisk**。

```text
odin uname -r = 5.4.259-g8cc268997371（QGKI 5.4，非 GKI）
    → 【KernelSU 官方不可用】→ Magisk（双链路，fork 已有全套）
    → 自编内核集成 KSU 超出本版范围，标记为可选/不做
```

### 4.2 Magisk 双链路（fork 已有，直接沿用）

| 事项 | 说明 |
|------|------|
| 双通道 | 稳定版 + Alpha（`devices/odin/magisk/`、`devices/odin/magisk-alpha/`） |
| UI 滑动确认 | 危险操作确认 |
| CLI 安装 | `--install`（稳定版）/ `--install-alpha`（Alpha） |
| **shell 预授权** | 种子 `magisk.db`（`seed_magisk_db`，`magisk.rs:455`），`policies` 表：uid 2000/10149 `policy=2`（allow）→ shell / MMRL 免弹窗 |
| 种子来源 | `devices/odin/magisk/magisk.db.template`（SQLite 模板，`policies(uid, policy, until, logging, notification)`） |

---

## 五、功能点（基础 + MIX4 专属，不含高级特性）

### A. Recovery 核心

| # | 功能 | 关键实现点 |
|---|------|------------|
| A1 | **DE 解密** | 走第三节 HIDL 路径；挂 metadata 加密的 /data |
| A2 | **CE 解密** | gatekeeper + 凭据文件；每次开机重新输 PIN |
| A3 | 文件管理 | 浏览/复制/移动/删除/重命名/权限 |
| A4 | 终端 | recovery 内 root shell |
| A5 | 备份/恢复 | 分区与 data → 内部存储或 U 盘（`[backup]`：efs + data_skipped） |
| A6 | 挂载/卸载 | super 逻辑分区等 |
| A7 | fsck / relabel | 文件系统检查、SELinux 标签 |
| A8 | 擦除 | 分区级清除 + 滑动确认（`[wipe] logs` 按 odin） |
| A9 | **安装：OTA / zip / 镜像 / sideload** | 镜像按内容识别分区；sparse 展开 |
| A10 | **槽位页 / 双系统页** | 查看切换槽；第二系统安装/切换/卸载 |
| A11 | **keep_recovery** | 系统 OTA 后把 Skyward 写回被覆盖的槽 |

> ⚠️ 本版**不含** Skyward 自更新（在线升级/检查更新）——见完整功能版。安装 zip/OTA 走本地，不联网。

### B. 双槽启动（无独立 recovery 分区 → recovery-as-boot）

| # | 功能 | 关键实现点 |
|---|------|------------|
| B1 | **已装 root** | boot_a=系统+Magisk，boot_b=Skyward；默认 active=A |
| B2 | **卸 root 后** | **两槽都写 Skyward**；备份 stock 到 `/data/skyward/system-boot.img`；默认 active=A |
| B3 | **`skyward_slot` 模块** | 装 root 时自动写入；系统里 `reboot,recovery` → `set_active(B)` |
| B4 | **`start_system`** | Skyward 重启到系统时切到系统槽 |
| B5 | recovery 启动钉槽 | `set_active(当前)` + `mark_successful` |
| B6 | `recovery_home()` | 无 `recovery_a/b` → 用 **boot**（upgrade/keep 必须用；`recovery_home()="boot"`） |

### C. Magisk 全链路（本版唯一 Root 方案）

| # | 功能 | 关键实现点 |
|---|------|------------|
| C1 | **Magisk 双通道** | 稳定版 + Alpha；UI 滑动确认 + CLI `--install` / `--install-alpha` |
| C2 | **一键卸载换链路** | 还原 stock → 两槽 Skyward → 清 root 数据 → `set_active(A)` |
| C3 | **shell 预授权** | 种子 `magisk.db`：uid 2000/10149 `policy=2`（allow） |
| C4 | 模块管理 | 列表/启停/标记删除（Magisk 页） |

> ⚠️ 本版**不含** KernelSU（GKI 机型才走 KSU）——见完整功能版。odin 判定为 Magisk，无 KSU 分支。

### D. 触觉 / 充电

| # | 功能 | 关键实现点 |
|---|------|------------|
| D1 | **50ms 点击** | 快起→平台→慢收，峰值归一化；AW8697 `gain`/`vmax`（`haptics.rs:211` `lift_driver` 写 `gain=0x80`、`vmax=0x31`） |
| D2 | 无级强度 | `scale_samples=true`；`strength = { lightest = 0.2, strongest = 1.0 }`（odin.toml） |
| D3 | **充电修复** | 写 USB `input_current_limit`（`odin.toml` `[charging] input_current_limit = 500000`，约 500000µA），启动时 + 3s 后各一次 |

### E. UI / 工程

| # | 功能 | 关键实现点 |
|---|------|------------|
| E1 | 滑动确认 | 安装/卸载/擦除等危险操作 |
| E2 | 15 语文案 | Root 双通道、卸载等 |
| E3 | 分栏侧栏 | 宽屏；Root 页归 Advanced |
| E4 | 适配包结构 | `devices/odin/`：toml + root 工具 + pack 脚本 + README |

---

## 六、关键步骤（执行顺序）

### 阶段 1 — 探测
1. 插上 MIX 4 ADB → 跑第 2.1 节脚本（输出 `probe/*.txt`）
2. 按 2.2 决策表得出：**解密=HIDL** / **Root=Magisk** / **刷写目标=boot_b**
3. 核对 `devices/odin/odin.toml` 与探测结果（字段已按 odin 填好，本机只做核对）

### 阶段 2 — 构建
```bash
cargo ndk -t arm64-v8a -P 30 build --release -p skyward
RUSTFLAGS=-C target-feature=+crt-static cargo ndk -t arm64-v8a --platform 30 \
  build --release -p skyward-system-init --target-dir target/system-init
python devices/odin/pack/build.py   # --stock --binary --system-init --config --libs-dir ...
```

### 阶段 3 — 首次刷入（必须 fastboot）
```bash
fastboot flash boot_b out/skyward-odin.img   # 无 recovery 分区 → 刷 boot_b
fastboot set_active b
fastboot reboot recovery
```

### 阶段 4 — 功能联调（按依赖顺序）
1. UI / 触控 / 显示
2. **DE 解密**（HIDL 路径，第三节）→ 挂 /data，读文件
3. **CE 解密**（输锁屏 PIN）
4. **Magisk**（`--install` / `--install-alpha`）→ 系统 root + 切槽回 recovery
5. 触觉（有感、可调 0.2–1.0）
6. 充电（`current_now` 为负）
7. 卸载 → 两槽 Skyward → 再装回日常链路

### 阶段 5 — 收尾
- fork 上游 `git fetch && merge`；冲突见 `docs/CHANGES.md`
- `devices/odin/README.md` 记 stock/libs 路径、探测输出与坑
- 构建产物不进 git

---

## 七、设计约定（必须遵守）

| 约定 | 原因 |
|------|------|
| recovery 写 `boot_b`（无独立 recovery 分区） | 不盖系统；`recovery_home()="boot"` |
| root 装/卸才写系统槽 boot（写 `boot_a`） | 明确例外 |
| 只刷 boot_b，`set_active b` 后 `reboot recovery` | recovery-as-boot 唯一入口 |
| 不 wipe / 不 lock / 不 erase 用户数据 | 红线 |
| 无 recovery 分区 → `recovery_home()="boot"` | 上游写死 recovery 会失败 |
| 卸 root → **两槽都 Skyward** | erofs 只读，无 root 无法切槽 |
| 装 root → 自动写 `skyward_slot` | 系统侧唯一可靠切槽钩子 |
| Magisk → 种子 `magisk.db` 授权 shell | 免弹窗（uid 2000/10149 policy=2） |
| **解密路径以 vintf 探测为准，不按机型硬编码** | 升级系统不改 vendor |
| HIDL 机型：RPMB/QSEE `[[owners]]`、`RECOVERY_PATCH` 属性必须配 | odin 根因（-33 / HAL 卡死） |
| **范围边界**：不做蜂窝 / KernelSU / Wi-Fi 深度 / 自更新 | 见开头范围声明 |

---

## 八、参考文件地图（fork 源码内）

| 路径 | 用途 |
|------|------|
| `devices/odin/odin.toml` | 设备描述（HIDL/owners/触觉/充电全套，**本版直接用**） |
| `devices/odin/libs/` | 系统 so 快照（解密 + 触控依赖，AOSP 许可） |
| `devices/odin/pack/{build,odin_pack}.py` | 打包 |
| `devices/odin/magisk{,-alpha}/` | Magisk 工具 + `magisk.db.template` |
| `crates/skyward-crypto/src/keymint.rs` | KeyMint AIDL（官方默认，本机不用） |
| `crates/skyward-crypto/src/keymaster_hidl.rs` | **HIDL 回退（odin 新增，本机必需）** |
| `crates/skyward-crypto/src/keyservice.rs` | KeyMint/HIDL 自动二选一（`open()`） |
| `crates/skyward/src/magisk.rs` | Magisk 双链路装/卸 + `seed_magisk_db` |
| `crates/skyward-install/src/{image,upgrade,keep}.rs` | recovery_home / 升级 / OTA 保留 |
| `crates/skyward/src/{haptics,waveform}.rs` | 触觉（AW8697 gain/vmax/f0） |
| `docs/FEATURES.md` | 功能全集（母本；基线标注 v0.5.2 已过时） |
| `docs/CHANGES.md` | 相对上游改动清单 |
| `docs/ADAPTATION.md` | 适配步骤摘要 |

---

## 九、验收清单（全部通过才算完成）

- [ ] 阶段 0 探测输出齐全（`probe/*.txt`），决策记录写明解密=HIDL / Root=Magisk / 刷写目标=boot_b
- [ ] `fastboot reboot recovery` 进入 Skyward（首刷后）
- [ ] DE：挂载 /data，能列目录
- [ ] CE：输 PIN 后能读用户文件
- [ ] 触控滑动、点击正常
- [ ] 触觉有感，强度滑条 0.2–1.0 连续
- [ ] 插线充电：`current_now` 为负（充电修复生效）
- [ ] **Magisk：系统能 root**（`su -c id` 返回 uid 0）
- [ ] `skyward_slot` 在模块列表里；系统 `reboot recovery` → 回到 Skyward（无电脑）
- [ ] 卸载 → 两槽 Skyward，默认开机进 Skyward；再装回 → 日常链路恢复

---

## 十、Token 预估

| 场景 | 约 Token |
|------|----------|
| 探测 + TOML + 打包，不真机排错 | **30k – 60k** |
| 有 odin 模板，HIDL 换路径微调 | **80k – 150k** |
| **按本文清单做 MIX4 fork 适配（本版）** | **150k – 250k** |
| HIDL 老机型解密攻坚（照抄 odin 后微调） | **200k – 400k** |

> 本版为「基础 + MIX4 专属」简版，Token 上限同完整版下限（不含蜂窝/KSU 攻坚的增量）。单轮 128k–200k 窗口通常装不下全程 → **多轮对话**；每轮保留「已改文件清单 + 真机报错原文 + probe 输出」。

---

## 十一、给执行模型的输出要求

每个阶段结束时输出：

1. **探测与决策**（解密=HIDL / Root=Magisk / 刷写目标=boot_b，附关键探测行原文）
2. **改动文件**（路径 + 一行说明）
3. **真机命令与原文输出**（getprop / dmesg / 刷入日志）
4. **验收清单勾选情况**
5. **未决问题**（缺哪个 so / sysfs / 哪次 panic）
6. **下一步唯一动作**（一次只推进一件事）

失败时必须贴 **完整内核或崩溃日志**，禁止只写「起不来」。

---

> 与完整功能版 `ADAPT_PROMPT.md` 配套；蜂窝 / KernelSU / Wi-Fi 深度 / 自更新等高级特性见该版。

