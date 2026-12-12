# 机型适配说明

如何在 Skyward 上适配一款新手机，以及 odin（MIX 4）已经做了什么。

---

## 1. 适配包能做什么、不能做什么

| 形态 | 可行 |
|------|------|
| 设备配置 + 工具 + 打包脚本（`devices/<codename>/`） | ✅ 本仓库模式 |
| 含 stock boot + 系统 libs 的可刷镜像 | ⚠️ stock boot 每机自备；**odin 的 libs 已随仓库自带**（`devices/odin/libs/`），新机型需自采 |
| 纯源码、无真机 dump 即可刷 | ❌ 做不到 |

可启动镜像必须有该机的 **stock `boot.img`** 和 recovery 依赖的 **系统 `.so`**。二者因机型而异：odin 的 so 快照（20 个 AOSP 许可库）已经收进 `devices/odin/libs/`，其余机型仍要从该机系统里采集，不能当通用源码包正文。

---

## 2. 新机型目录模板

```text
devices/<codename>/
  <codename>.toml       # 设备描述（必须）
  libs/                 # 系统 so 快照（建议随仓库自带，odin 已这样做）
  magisk/               # 可选：Magisk 稳定工具
  magisk-alpha/         # 可选：Magisk Alpha 工具
  pack/
    <codename>_pack.py  # 打包器（可从 odin_pack.py 改）
    build.py            # 读环境变量，调用 pack
  README.md             # 本机：stock 路径、libs 来源、已知问题
```

---

## 3. `<codename>.toml` 要点

从 `devices/odin/odin.toml` 复制后按真机改：

| 段 | 改什么 |
|----|--------|
| `[device]` | codename、品牌、型号、A/B、SoC 文案、版本属性名 |
| `[display]` | 分辨率、dpi |
| `[modules]` | 内核模块来源与触控等 load 列表 |
| `[[owners]]` | 触控/QSEE/ION 等节点属主 |
| `[[service]]` | qseecomd、keymaster、gatekeeper、boot HAL、CPU governor |
| `[libraries]` | 需从系统拷贝的 so |
| `[wlan]` | 驱动模块、**固件文件列表**（缺文件可能 panic） |
| `[update]` / `[backup]` / `[wipe]` | 更新服、备份排除、日志路径 |
| `[haptics]` | 谐振 sysfs、strength、是否 scale_samples |

**MIX 4 特有（odin）：**

- fstab 在 `fstab.default`（代码侧已支持）
- Keymaster **4.1** HIDL + QSEE；`LD_PRELOAD` 装载系统 `libhidlbase`
- WLAN：`cnss2` → `fs_ready=1` → `qca_cld3_wlan`；必须先放好 `amss.bin`
- 触觉：AW8697，`scale_samples = true`
- recovery 在 B、系统在 A：`mount_system_slotselect()` 保证固件/密钥跟系统槽

---

## 4. 构建与刷写（odin）

```bash
# 1) 编 recovery 二进制
cd /path/to/skyward
cargo ndk -t arm64-v8a -P 30 build --release -p skyward

# 2) 打包（libs 已随仓库自带，只需 stock boot）
export SKYWARD_ODIN_STOCK=/path/to/boot.img
# 可选：SKYWARD_ODIN_LIBS 覆盖默认的 devices/odin/libs
python devices/odin/pack/build.py
# → out/skyward-odin.img

# 3) 刷写（仅目标机；先 bootloader）
fastboot -s <serial> flash boot_b out/skyward-odin.img
fastboot -s <serial> set_active b
fastboot -s <serial> reboot recovery
```

**红线：** 只写 `boot_b`（Skyward）；不 wipe / 不 lock；Magisk 一键安装写 `boot_a` 为明确例外。

---

## 5. 上游同步

```bash
git remote add upstream https://github.com/kirklin/skyward.git  # 若尚未添加
git fetch upstream
git merge upstream/main
# 解决冲突后：
cargo ndk -t arm64-v8a -P 30 build --release -p skyward
python devices/odin/pack/build.py
# 真机回归：解密、WiFi、Magisk 一键安装、槽位切换
```

冲突高发文件见 `docs/CHANGES.md` 第 4 节。

---

## 6. 自动出镜像

见 `devices/odin/pack/build.py`。输入来自环境变量或本树路径；CI/本机脚本只需：

1. `cargo ndk … build --release -p skyward`
2. 设置 `SKYWARD_ODIN_STOCK`（libs 默认用 `devices/odin/libs`，`SKYWARD_ODIN_LIBS` 可覆盖）
3. `python devices/odin/pack/build.py`

产物默认在 `out/skyward-odin.img`（已 gitignore）。
