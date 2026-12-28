# MIX 4 (odin) × Skyward — 功能详细说明

本文描述本工程在小米 MIX 4（odin）上实现的全部功能：Skyward recovery 核心能力、Magisk 全链路、双槽启动策略、以及相对上游新增的机型适配。

**基线：** `kirklin/skyward`（已合并至 v0.5.2）+ odin 适配  
**设备：** Xiaomi MIX 4 / SM8350 / 2106118C，解锁 bootloader  
**布局：** recovery-as-boot（无独立 recovery 分区），A/B 双槽

---

## 一、总体架构

### 1.1 双槽角色

| 槽位 | 装了 Magisk 后 | 卸了 Magisk 后 |
|------|----------------|----------------|
| **boot_a** | 系统 + Magisk（日常启动） | Skyward recovery |
| **boot_b** | Skyward recovery | Skyward recovery |

- **系统数据**（super / userdata）双槽共用，与 boot 镜像无关。  
- **默认启动槽**由「装/卸 Magisk」时的 `set_active` 决定。  
- 两槽 boot 都是完整 Android boot 镜像（内核 + ramdisk），Skyward 作为 recovery 注入 ramdisk。

### 1.2 启动链路

```text
【装了 Magisk】
  开机 → active=A → 系统 + Magisk
  系统里 reboot recovery → skyward_slot 模块 slot-watch → set_active(B) → Skyward
  Skyward 里 重启系统 → start_system → set_active(A) → 系统

【卸了 Magisk】
  开机 → active=A → Skyward（两槽都是 Skyward，任意槽都能进）
  Skyward 里 重启系统 → 若 B 上仍有系统 boot 则切 B；否则提示先装 Magisk
  （卸载时会把 stock 系统 boot 备份到 /data/skyward/system-boot.img）
```

### 1.3 与系统分区的关系

- 系统镜像在 **super 逻辑分区**，A/B 共用。  
- recovery **只读** 系统（erofs），不向 /system 写 init 服务。  
- 因此「无 Magisk 时从系统一键回 recovery」做不到——切槽需要 root 或 fastboot；卸载后靠 **两槽都是 Skyward** 保证进 recovery。

---

## 二、Skyward Recovery 核心功能

### 2.1 数据与文件

| 功能 | 说明 |
|------|------|
| **DE 解密** | 打开 metadata 加密的 /data；MIX 4 走 Keymaster 4.1 HIDL + QSEE |
| **CE 解密** | 用户凭据文件（锁屏 PIN/图案/密码）；每次开机需重新解锁 |
| 文件管理 | 浏览、复制、移动、删除、重命名、权限 |
| 终端 | recovery 内 root shell |
| 备份 / 恢复 | 分区与 data 备份到内部存储或 U 盘 |
| 挂载 / 卸载 | super 逻辑分区、vendor 等 |
| fsck / relabel | 文件系统检查、SELinux 标签修复 |
| 擦除 | 按分区清除（cache、userdata 等），带二次确认 |

### 2.2 安装

| 类型 | 说明 |
|------|------|
| A/B OTA 包 | update_engine 应用到非当前槽 |
| 可刷 zip | 运行包内安装脚本 |
| 分区镜像 | boot / init_boot / super / 任意 by-name 分区；sparse 自动展开 |
| 双系统包 | 安装到 data 分区，与主系统并存 |
| sideload | `adb sideload` |

安装前可选：校验 zip 签名、安装后自动把 Skyward 写回 recovery 分区（`keep_recovery`，recovery-as-boot 时写 boot）。

### 2.3 更新

| 更新对象 | 说明 |
|----------|------|
| **系统更新** | 下载完整 OTA → 校验 → 安装到另一槽 → 合并 snapshot |
| **Skyward 自更新** | GitHub release zip → 解压校验 codename → 写入含 Skyward 的 boot/recovery 槽；**绝不覆盖系统槽**（`recovery_home` 修复） |
| 检查更新 | 需已连网；未连网时跳转 Wi-Fi 页 |

### 2.4 槽位与双系统

- 槽位页：查看/切换下一启动槽  
- Systems 页：安装第二系统、切换、卸载  
- `slot-watch`：系统里监听 `sys.powerctl`，`reboot,recovery` 前 `set_active(B)`  
- `start_system`：Skyward 重启到系统时切到系统槽  
- recovery 启动时：钉住当前槽 + `mark_successful`，避免 bootloader 切走  

### 2.5 网络与外设

| 功能 | 说明 |
|------|------|
| Wi-Fi | 扫描/连接/保存密码（persist 分区）；隐藏网 auto-join；CLI `recovery wlan` |
| 蜂窝数据 | **两条路线均真机验收通过**：① **纯 Rust 拨号（默认交付，2026-12-28/29 A5）**——`crates/skyward/src/cellular.rs` 自持 modem/QMI：`/dev/subsys_modem` 持 fd 拉起 MSS（**不需要 `modem_loader.ko`**，镜像里没有该文件）、对齐 AERA 的绑定/拨号序列 → `rmnet_aera`（父 `rmnet_ipa0`、mux 1）→ 地址/路由/DNS；关 wlan0 后 `net_verify` **5/5 0% loss**、rx 实增（多轮复验含 OFF/ON 循环与无 `.ko` 镜像）。开机 ~14s 自动拨号（设置开关默认开）。② **AERA provider（2026-12-20 验收，2026-12-29 A/B 复验 5/5）**——`aera-cellular-provider` 独占 modem，`finit_module` 加载 `.ko`（**仅 provider 构建打包**），socket `/dev/socket/aera-cellular`、状态 `/tmp/aera-cellular/status.json`；provider 在时 CLI 委托给它、skyward 不自启 modem。验收细节与协议（WiFi 关、网关不回 ICMP 等）见 [`docs/CELLULAR_ROUTE.md`](CELLULAR_ROUTE.md) §2.5/§2.6 |
| 移动数据页 | 设置里的移动数据页：开关、状态（已连接/调制解调器在线/网络/运营商/信号/APN）与详情（IP/网关/DNS）。**无 provider 时同样完整可用（2026-12-29）**：状态由拨号写下的 `/skyward/run/cellular-link` 回退合成（按接口+默认路由判活），开关 ON 走后台 `place_call`+永久 hold（恢复链路先真实 ping 验活、不通则释放旧 hold 整套重拨），OFF 取消进行中的拨号并 down 链路，拨号中显示「启动中」；信号扇区来自 hold 线程每 30s 的 NAS 0x4f 采样（`bars/dbm/rat`）。运营商名来自服务网络的 PLMN 查表（`46011`→中国电信），不是 modem 的 operator 文本（本机非法 UTF-8，乱码）；SIM 的 `EF_SPN` 读不到（本机 modem 拒绝 UIM 读文件，QMI 48），所以 `spn` 分支未在真机跑到。PLMN/制式在数据关→开后保留 |
| 检查更新 | Magisk channel / 系统 update server；DNS 从 lease 落盘，CLI 与 UI 共享 |
| USB | adb、MTP 文件传输 |
| 触觉 | 见第三节 |
| 充电 | 见第四节 |
| 截图 | 保存到相册（需 CE 已解锁） |

---

## 三、触觉反馈（haptics）

| 项 | 实现 |
|----|------|
| 驱动 | AW8697（i2c），谐振频率从 `f0` sysfs 读取 |
| 波形 | 自绘：**约 50ms**，快起（18%）→ 平台满驱动 → 慢收（35%），峰值归一化 |
| 强度 | `scale_samples=true`，强度写入样本；滑条 `lightest=0.2` ~ `strongest=1.0` 连续可调 |
| 驱动增益 | 打开马达时写 `gain=0x80`、`vmax=0x31`，避免默认过轻 |
| 触发时机 | 点击控件、音量键调亮度等（与设置里的「触摸振动」一致） |
| 屏幕熄灭 ticks | 双击感短 tick，固定强度，不随滑条 |

---

## 四、充电

| 项 | 实现 |
|----|------|
| 根因 | 系统 USB `input_current_limit` 默认 100mA，只够维持、几乎不进电 |
| 修复 | recovery 启动时写入 `[charging] input_current_limit = 500000`（500mA），3 秒后再写一次防驱动复位 |
| 验证 | `batt_i` 为负值表示在充；`usb online=1` |

---

## 五、Magisk 全链路

### 5.1 一键安装（双通道）

| 通道 | 工具来源 | 版本 |
|------|----------|------|
| 稳定版 | `devices/odin/magisk/` | 30.7 |
| Alpha | `devices/odin/magisk-alpha/` | 0972f67d-alpha (31100) |

**安装步骤（`install_one_click`）：**
1. 探测 A/B 槽 boot 类型（Skyward / Magisk / stock）  
2. 确保系统 boot 在 A（必要时从备份恢复 stock 再打补丁）  
3. 用 `boot_patch.sh` 打 Magisk 补丁 → 写回 **boot_a**  
4. 确保 B 是 Skyward  
5. `set_active(A)` — 默认进系统  
6. 写入 **`skyward_slot` 模块**（系统里切槽用）  
7. 写入 **`magisk.db`**：shell(2000)、MMRL(10149) 允许 root，`su_biometric=0`  

**入口：** Magisk 页两行「一键安装（稳定版/Alpha）」，**滑动确认**；CLI `--install` / `--install-alpha`。

### 5.2 一键卸载（换链路）

**步骤（`uninstall_one_click`）：**
1. 若 A/B 仍有 Magisk，用 `magiskboot` 还原 stock，并备份到 `/data/skyward/system-boot.img`  
2. **两槽都写入 Skyward**  
3. `set_active(A)` — 默认进 Skyward  
4. 删除 `/data/adb/magisk*`、`magisk.db`、modules  

**结果：** 无 root 也能开机进 Skyward；再点一键安装即可回到「A=系统+Magisk」链路。  
**入口：** Magisk 页「卸载 Magisk」（红色滑条）；CLI `--uninstall`。

### 5.3 模块与更新检查

- 模块列表、启用/停用、标记删除（下次系统启动生效）  
- 「检查更新」查 Magisk stable channel；**未连网自动跳 Wi-Fi 页**（与系统更新一致）  
- **运行环境自愈（已修）**：真正原因不是「Magic Mount/Zygisk 收尾」，而是打补丁用的 ramdisk 只带 `magisk`+`init-ld`，缺 `magisk32`/`magiskpolicy`/`busybox`/`bootctl`，magiskd 首启无法自己补齐 `/data/adb/magisk`，App 才提示「修复运行环境」。现镜像 ramdisk 带全 10 个文件于 `system/bin/magisk-runtime/`，`magisk --ensure` 在开机与解密后自动同步到 `/data/adb/magisk`（已存在且字节数相同则跳过），**开机自动补齐，无需手动修复**。  
- 若 `/data` 未解密（加密且未进解密页），recovery 写不进 `/data/adb`，此时仍需进 App 手动修复一次。  
- 运行环境来源：`devices/odin/magisk-runtime/` 的 10 个文件取自真机修好的 `/data/adb/magisk`，`MAGISK_VER='0972f67d-alpha'`（code 31100），与镜像内 alpha 工具同版本；Magisk 为 GPL-3.0，随镜像一并分发。  

### 5.4 shell 预授权

安装时种子 `magisk.db`，ADB shell 与 MMRL **无需弹窗** 即可 `magisk su -c id`。  
裸 `su` 可能不在 PATH，用 `magisk su` 即可（Magic Mount 由开机自动补齐的运行环境挂上）。

---

## 六、相对上游的新增/修改（按模块）

| 模块 | 要点 |
|------|------|
| **crypto** | Keymaster 4.1 HIDL、keystore/gatekeeper/QSEE 解密链 |
| **block** | `fstab.default`、系统槽 slotselect 挂载 |
| **binder** | HIDL Parcel 兼容（libhidlbase） |
| **install** | `recovery_home()`：无 recovery 分区时 upgrade/keep 用 **boot**；绝不覆盖系统槽 |
| **magisk** | 双链路装/卸、slot 模块、db 授权、双通道工具 |
| **haptics** | 50ms 包络、gain/vmax、无级强度 |
| **wlan** | amss.bin 固件、DNS 落盘、CLI/UI 同步、离线跳转 |
| **charging** | USB input_current_limit |
| **UI** | Magisk 页、滑动确认、分栏侧栏含 Magisk、15 语文案 |
| **devices/odin/** | 机型 toml + Magisk 工具 + 打包脚本 |

---

## 七、使用流程速查

### 首次在新机上启用
1. 解锁 bootloader  
2. `fastboot flash boot_b skyward-odin.img && fastboot set_active b && fastboot reboot recovery`  
3. Skyward 里：解密 → 连 Wi-Fi → **一键安装 Magisk**  
4. 回系统：root + `skyward_slot` 已就位  

### 日常
| 操作 | 路径 |
|------|------|
| 进 Skyward | 系统里重启到 recovery（自动切槽）；或卸载后任意开机 |
| 用系统 | Skyward 里「重启到系统」 |
| 升级系统 | 安装页选 OTA，可选「安装后写回 Skyward」 |
| 升级 Skyward | Skyward 页「检查更新」→ 下载写入（不碰系统槽） |
| 换 Magisk 通道 | 卸载 → 再一键安装另一通道 |

### 红线
- 只写 `boot_b`（Magisk 装/卸写 `boot_a` 为明确例外）  
- 不 wipe / 不 lock / 不 erase 用户数据  
- 仅设备 `7395f737`（本工程验证机）  
- UI 持有 Wi-Fi 时禁止再跑 `recovery wlan`  

---

## 八、已知限制

| 项 | 说明 |
|----|------|
| 无 Magisk 从系统回 recovery | 系统 erofs 只读，无法装 init；需 fastboot 或装回 Magisk |
| Magisk App 修复 ×2 | recovery 打补丁后常见 |
| KernelSU | 本机 5.4 QGKI 不支持官方 KSU |
| 纯源码适配包 | 需有机型 stock boot（odin 的 libs 已随仓库自带，新机型需自采），不能「零 dump」一键出包 |
| 在线更新真机 OTA 全流程 | 代码已按 boot 路径改完，建议再完整回归一轮 |

---

*配套文档：`PROJECT.md`（总结）、`docs/CHANGES.md`（改动清单）、`docs/ADAPT_PROMPT.md`（他机适配提示词）、`docs/ADAPTATION.md`（适配步骤）。*
