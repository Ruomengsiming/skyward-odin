# MIX 4 (odin) × Skyward — 项目总结

**基线：** `kirklin/skyward` → 已合并上游 **v0.6.1**，本地与 fork 同步（`a94ac34`）  
**设备：** Xiaomi MIX 4（odin / SM8350 / 2106118C），序列号 `7395f737`  
**布局：** recovery-as-boot（**无 recovery 分区**）；A/B 双槽  
**源码：** `F:\DevCache\skyward_new\skyward`（fork：`Ruomengsiming/skyward-odin`）  
**适配提示词：** `E:\MiMoProject\mix4-twrp\ADAPT_PROMPT.md`（同 `docs/ADAPT_PROMPT.md`）

> 本文件的架构章节按 **2026-12-14 真机实测** 编写，取代早期「boot_b = 纯 Skyward 镜像」的旧设计描述。

---

## 1. 架构总览（实测）

```text
┌────────────────────────────────────────────────────────────────┐
│  每个槽的 boot 镜像 = stock kernel + stock 系统/recovery ramdisk │
│                      + 内嵌 Skyward + （A 槽另有 Magisk）        │
│                                                                │
│  boot_a = … + Skyward 0.6.1 + Magisk   ← 日常系统槽（有 root）   │
│  boot_b = … + Skyward 0.6.1            ← 备用系统槽（无 root）   │
│                                                                │
│  正常启动：init → 系统启动流程 → Android                        │
│      A：Magisk 起作用 → root 可用                               │
│      B：无 Magisk → 无 root                                     │
│  recovery 模式：init → 执行 /system/bin/recovery → Skyward      │
│      两个槽各自的内嵌 Skyward都能就地启动，无需切槽              │
└────────────────────────────────────────────────────────────────┘

super / userdata：系统数据双槽共用，与 boot 镜像无关
```

**内嵌布局（ramdisk 内，实测解包确认）：**

| 组件 | 位置 | 生效时机 |
|------|------|---------|
| Skyward 二进制 | `system/bin/recovery`（11,226,120 B @0.6.1） | **仅 recovery 模式**（init 执行） |
| Skyward 数据 | `skyward/`（device.toml、system-init、字体） | 同上 |
| Magisk | `.backup/` + `overlay.d/` + magiskinit | **仅正常启动**（系统 root） |
| 系统 ramdisk | `init`、`sepolicy`、`prop.default`、`init.recovery.qcom.rc`… | 正常启动 |

**共存与互不干扰（原始目标的实现）：**
- **Magisk 更新**（重新补丁 A 的 ramdisk）→ 不碰 B 的内嵌 Skyward；A 的 Skyward 由 Magisk `.backup` 保护
- **Skyward 更新**（替换 `system/bin/recovery` + `skyward/`）→ 不碰 Magisk 的 overlay
- 2026-12-14 已将两槽内嵌 Skyward **统一升级到 0.6.1**（A 槽原位手术保留 Magisk，B 槽整刷）

---

## 2. 启动与切槽机制

| 动作 | 实测行为 |
|------|---------|
| 系统正常开机 | 引导 active 槽的 boot → Android（A 带 root / B 不带） |
| 系统里 `reboot recovery` | `skyward_slot` 模块的 slot-watch 先 `set_active(B)` → 引导 B 的 boot 以 recovery 模式启动 → **B 的内嵌 Skyward** |
| Skyward 里「重启系统」 | `start_system()`：active 若是 recovery 槽则切回 A → 引导 A 的系统 |
| 任意槽直接以 recovery 模式引导 | **都能进该槽的内嵌 Skyward**（内嵌模型下切槽非必需） |

**`skyward_slot` 模块**（`/data/adb/modules/skyward_slot/`，仍安装并运行）：
- `post-fs-data.sh` / `service.sh` 启动 `skyward slot-watch`（5ms 轮询 `sys.powerctl`）
- 看到 `reboot,recovery` → `set_active(B)` → 回 recovery 时落在 B
- 内嵌模型下属**旧双槽设计的遗留**（两槽都有 Skyward，切不切都能进），但当前行为无害且已实测生效

**stock 备份：** `/data/skyward/system-boot.img` = 真 stock（与 payload `boot.img` 逐字节一致），供一键装卸 Magisk 使用。

---

## 3. 已完成功能（真机实测）

### Skyward 核心
- 安装 / 备份 / 恢复 / 挂载 / **DE 解密**（Keymaster 4.1 HIDL + QSEE；**CE 密码已关，实测 `every user's own files can be read`**）
- 文件管理、终端、fsck、relabel、双系统页
- 槽位页、重启钉槽、`slot-watch`、`start_system`
- UI WiFi（隐藏网自动连接）、检查更新离线跳 Wi-Fi 页
- 触觉：50ms 点击、快起+平台+慢收、峰值归一、AW8697 gain/vmax、`lightest=0.2`
- 充电：拉高 USB `input_current_limit`（约 500mA），修复「插线不充」

### Magisk 全链路
| 功能 | 状态 |
|------|------|
| 一键安装 稳定 30.7 / Alpha 31100 | ✅ UI + CLI，带滑动确认 |
| 一键卸载 | ✅ 恢复 stock → 两槽都写 Skyward → `set_active(A)` → 清 `/data/adb` |
| `skyward_slot` 模块 | ✅ 安装 Magisk 时自动写入（现仍运行，见 §2） |
| shell 预授权 | ✅ `magisk.db`：uid 2000 / 10149 = allow |
| 模块管理 / 更新检查 | ✅ |

### 上游 v0.6.x 合入后新增（另一台电脑完成）
- **蜂窝数据拨号（QRTR/QMI）**：`cellular.rs`、`qmi.rs`、`docs/CELLULAR_HANDOFF.md`
- 文本编辑器（撤销/查找替换/行号/多点触控）、擦除页重做、备份命名、USB adb 开关、断点续传、SNTP 对时等（详见 `docs/CHANGES.md`）
- 许可证变更为 **AGPL v3+**

### 升级路径
- `image::recovery_home()`：有 `recovery_a/b` 用 recovery，否则用 **boot**
- 在线更新 / 系统 OTA + keep_recovery：绝不覆盖正在使用的系统 boot（代码见 `docs/CHANGES.md`）

---

## 4. 关键设计决策

1. **内嵌式 recovery-as-boot**：Skyward 以 `/system/bin/recovery` 内嵌进每个槽的 stock ramdisk——正常启动是系统，recovery 模式是 Skyward，**同一个镜像两种身份**
2. **无 recovery 分区**：分区表只有 `boot_a/b` + `vendor_boot_a/b`（实测）
3. **系统数据在 super**，boot 只换内核+ramdisk；「A/B 系统一致」指 super 共用
4. **Magisk 只住 A**：`.backup` 机制保护内嵌 Skyward；卸载后两槽皆 Skyward 保底
5. **Magisk 工具双通道**打包进 ramdisk，不依赖外网 zip
6. **KernelSU 不可用**：内核 `5.4.259-qgki`，官方要求 GKI 5.10+
7. **RPMB 节点权限**（`odin.toml` `[[owners]]`）是 HIDL 解密的根因修复，不可回退

---

## 5. 目录结构

```text
skyward/
├── devices/odin/                 # 机型适配包
│   ├── odin.toml                # 设备描述（haptics/WLAN/keymaster/充电/服务）
│   ├── libs/                    # 系统 so 快照（20 个，AOSP 许可，随仓库自带）
│   ├── magisk/                  # Magisk 30.7 工具 + magisk.db.template
│   ├── magisk-alpha/            # Magisk Alpha 31100 工具
│   ├── pack/odin_pack.py        # boot 打包：stock ramdisk + 注入 Skyward
│   └── pack/build.py            # 自动出镜像入口（libs 默认取 devices/odin/libs）
├── docs/
│   ├── CHANGES.md               # 相对官方的改动清单
│   ├── FEATURES.md              # 功能全集
│   ├── ADAPT_PROMPT.md          # 他机适配提示词（探测优先）
│   └── CELLULAR_HANDOFF.md      # 蜂窝拨号交接文档
└── crates/skyward/              # 主程序（magisk/haptics/wlan/cellular/…）

E:\MiMoProject\mix4-twrp\
├── build_odin.py               # 兼容入口 → devices/odin/pack/build.py
├── PROJECT.md                  # 本总结
└── libs/                       # 系统 so 本地快照（副本已入库 devices/odin/libs/）
```

---

## 6. 构建与刷写

```text
# 1. 交叉编译
cargo ndk -t arm64-v8a -P 30 build --release -p skyward
RUSTFLAGS=-C target-feature=+crt-static cargo ndk -t arm64-v8a --platform 30 \
  build --release -p skyward-system-init --target-dir target/system-init

# 2. 打包（需 stock boot；libs 随仓库自带）
set SKYWARD_ODIN_STOCK=...boot.img
python devices/odin/pack/build.py     # → out/skyward-odin.img（完整 boot 镜像，内嵌 Skyward）

# 3. 刷写
fastboot -s 7395f737 flash boot_b out/skyward-odin.img   # 红线：只写 boot_b
fastboot -s 7395f737 set_active b
fastboot -s 7395f737 reboot recovery   # 不要 fastboot reboot
```

**升级两槽内嵌 Skyward（保留 A 的 Magisk）的办法（2026-12-14 实操）：**
1. B 槽：整刷新镜像（`dd` 或 fastboot，B 无 Magisk 无需保留）
2. A 槽：`magiskboot unpack` → `cpio "add …"` **原位替换** `system/bin/recovery` + `skyward/*` → `repack` → 写回（Magisk 的 `.backup`/`overlay.d` 不动）
   - ⚠️ magiskboot 的 cpio 子命令参数必须**整体加引号**：`cpio ramdisk.cpio "add 0755 entry file"`

**红线：** 只写 `boot_b`（Magisk 装/卸、内嵌升级写 `boot_a` 为明确例外）；不 wipe / 不 lock；仅 `7395f737`。

---

## 7. 改动相对官方（摘要）

| 模块 | 内容 |
|------|------|
| crypto | Keymaster 4.1 HIDL、keystore/gatekeeper 适配、keystore2/refused |
| block | `fstab.default`、系统槽 slotselect 挂载 |
| binder | HIDL Parcel 兼容 |
| install | `recovery_home`、upgrade/keep 的 boot 路径 |
| magisk.rs | 双通道安装、卸载换槽、slot 模块、db 授权 |
| cellular | QRTR/QMI 蜂窝数据拨号（v0.6.x 后新增） |
| haptics/waveform | 50ms 包络、gain/vmax |
| wlan | amss.bin 固件、DNS 落盘、CLI 与 UI 同步 |
| UI | Magisk 页、滑动确认、编辑器、15 语 |

完整列表见 `docs/CHANGES.md`。

---

## 8. 已知限制 / 待办

| 项 | 说明 |
|----|------|
| `skyward_slot` 切槽 | 内嵌模型下非必需（两槽皆 Skyward），仍运行、行为无害；可考虑精简 |
| Magisk App 修复 ×2 | recovery 打补丁后首启常见，修完即可 |
| 裸 `su` 不在 PATH | 用 `magisk su`；App 修复后 Magic Mount 会挂上 |
| KernelSU | 不支持本机内核（5.4 QGKI），需自编内核 |
| 在线更新真机 OTA 全流程 | 代码已按 boot 路径改完，建议完整回归一轮 |
| 蜂窝拨号真机回归 | 代码已合入，`docs/CELLULAR_HANDOFF.md` 有待联调项 |
| 主机 `cargo test` | Windows 下部分 crate 编不过（unix API）；交叉编译已过 |

---

## 9. 测试基线（2026-12-14）

| 项 | 结果 |
|----|------|
| 两槽内嵌 Skyward 统一 0.6.1 | ✅ 分区级解包验证（A 手术保留 Magisk，B 整刷） |
| recovery 启动（0.6.1） | ✅ `odin 0.6.1 recovery up` |
| DE 解密挂载 /data | ✅ `dm-6 holds f2fs at /data`，fsck 0 错误 |
| CE（密码已关） | ✅ `every user's own files can be read` |
| A 槽系统 + root | ✅ `boot_completed=1`、`0972f67d-alpha`、`su -c id`=root |
| reboot recovery 切槽 | ✅ skyward_slot 切 B，B 的 0.6.1 recovery 启动 |
| recovery 重启系统 | ✅ `start_system` 切回 A，系统正常 |
| `skyward-ui` 单测（历史） | 360/360 |
| WiFi / 充电 / 震动（历史实测） | ✅ |

---

*架构章节按 2026-12-14 实测重写；上游同步与 CI 出镜像见 `docs/ADAPTATION.md`。*
