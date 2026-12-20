# 相对官方 Skyward 的改动说明

基线：`origin/main` @ `ab38ab3`（https://github.com/kirklin/skyward.git），已合并上游至 `99785c2`（v0.6.1 与 issue 模板之后）  
范围：本仓库相对上述基线的全部修改与新增；上游自身的提交不在其列。

---

## 1. 改动总览

| 类别 | 规模 | 说明 |
|------|------|------|
| 修改的已有文件 | ~50 | 见下表按模块 |
| 新增源码文件 | 8 | Magisk / Keymaster HIDL / 蜂窝 QMI 等 |
| 新增设备配置 | `devices/odin/` | MIX 4 (odin) 适配包 |
| 语言包 | 15 | Magisk 双通道一键安装文案 |

约 **+3100 / −220** 行（不含未跟踪的二进制工具与镜像）。

---

## 2. 按模块的更改

### 2.1 解密与密钥链（`skyward-crypto`）

| 文件 | 改动 |
|------|------|
| `keymaster_hidl.rs` **（新）** | Keymaster 4.1 HIDL 客户端：generateKey / getKeyCharacteristics / begin / upgrade 等，参数布局按 MIX 4 的 TA 对齐 |
| `keyservice.rs` **（新）** | 与系统 key service 交互的辅助 |
| `keystore.rs` | StoredKey 加载、binding、metadata key 解码（剥 `pKMblob` 前缀） |
| `gatekeeper.rs` / `keystore2.rs` / `data.rs` / `keymint.rs` | 与上述链路配套的类型与调用调整 |
| `lib.rs` / `Cargo.toml` | 导出新模块 |

**目的：** 在 recovery 中打开 `/data`（DE/CE），MIX 4 使用 Keymaster 4.1 + QSEE，而非 AOSP 默认路径。

### 2.2 分区表与槽位（`skyward-block`、`skyward-vab`）

| 文件 | 改动 |
|------|------|
| `fstab.rs` | 增加 `fstab.default` 路径；`device()` 改用 **系统槽** 后缀；新增 `mount_system_slotselect()`：recovery 与系统不同槽时，挂载系统槽的 slotselect 分区（固件/keymaster 与安装系统一致） |
| `lib.rs` | `system_slot_suffix` 等辅助 |
| `skyward-vab/boot.rs` | 槽位启动/切换相关修正 |

**目的：** MIX 4 用 `fstab.default`；系统槽与 recovery 槽分离时，固件与密钥必须来自系统槽。

### 2.3 Binder / HIDL（`skyward-binder`）

- `hidl.rs`：Parcel 补齐（`markSensitive`、读写布局等），使安装系统的 `libhidlbase` 与 recovery 侧可互通，keymaster HAL 可注册。

### 2.4 Magisk 全链路（新功能）

| 位置 | 内容 |
|------|------|
| `crates/skyward/src/magisk.rs` **（新）** | 双链路：`install_one_click` / `uninstall_one_click`；槽位探测（magiskboot）；`skyward_slot` 模块自动写入；`magisk.db` 预授权 shell |
| `crates/skyward-net/src/magisk.rs` **（新）** | stable channel 版本检查 |
| `crates/skyward-ui/src/app/magisk.rs` **（新）** | Magisk 页状态 |
| `main.rs` | CLI：`magisk` 子命令（模块、`--check`、`--install`、`--install-alpha`、`--uninstall`） |
| `ui.rs` / `skyward-ui` | Magisk 页、滑动确认、双通道安装/卸载 |
| `locales/*.toml` | `one_click` / `one_click_alpha` / `uninstall_magisk` 等 15 语 |
| `devices/odin/magisk/` | Magisk **30.7** + `magisk.db.template` |
| `devices/odin/magisk-alpha/` | Magisk **Alpha 31100** |

**双链路状态机：**

| 状态 | boot_a | boot_b | 默认启动 | 进 recovery |
|------|--------|--------|----------|-------------|
| 装 Magisk | Magisk 系统 | Skyward | A 系统 | `skyward_slot` → `set_active(B)` |
| 卸 Magisk | Skyward | Skyward | A Skyward | 无需切槽 |

安装时写 `magisk.db`：shell(2000)/MMRL(10149) `policy=2`，`su_biometric=0`。

### 2.4b 升级与保留 Skyward（recovery-as-boot 修复）

| 文件 | 改动 |
|------|------|
| `skyward-install/src/image.rs` | 新增 `recovery_home(dir)`：有 `recovery_a/b` 用 `"recovery"`，否则 `"boot"` |
| `skyward-install/src/upgrade.rs` | 在线更新写 `recovery_home`；boot 模式**只写已含 Skyward 的槽**，绝不覆盖系统 boot |
| `skyward-install/src/keep.rs` | 系统 OTA 后保留：boot 模式**绝不写 next（新系统槽）**，只把 Skyward 写回非 next 的 recovery 槽 |

**目的：** MIX 4 无 recovery 分区；上游写死 `recovery` 会导致在线更新/OTA 保留失败或盖掉系统。

### 2.5 触觉（`haptics.rs`、`waveform.rs`、`odin.toml`）

- 点击波形：约 **50ms**，快起 → 平台 → 慢收，峰值归一化  
- AW8697：打开马达时提升 `gain`/`vmax`  
- `scale_samples = true`，强度进样本  
- `strength = { lightest = 0.2, strongest = 1.0 }`（无级，不锁死下限）

### 2.6 WLAN（`wlan.rs`、`odin.toml`）

- 密码持久化到 persist 分区  
- 固件列表含 **`qca6490/amss.bin`**（缺则 `fs_ready` 后内核崩溃）  
- cnss2 → `fs_ready` → `qca_cld3_wlan` 加载顺序  
- CLI 连接后 DNS 落盘；UI `CheckMagisk`/`CheckSkyward` 可读；离线检查跳 Wi-Fi 页  

### 2.7 充电（`odin.toml` + `main.rs`）

- `[charging] input_current_limit = 500000`：启动时（及 3s 后）拉高 USB 输入电流，修复 recovery 下「插线不充」

### 2.7b 蜂窝数据拨号（新功能）

在 recovery 里把 SIM 卡的数据呼叫起来，让没有 Wi-Fi 时也能联网。

| 文件 | 内容 |
|------|------|
| `skyward-net/src/qmi.rs` **（新）** | QRTR 传输与 QMI 报文：`AF_QIPCRTR` socket、事务匹配、服务客户端（`find_modem` 探测 modem 所在节点）。两处易错：Android bionic 的 `AF_QIPCRTR` 是 **42**（43 是 `AF_SMC`）；`sockaddr_qipcrtr` 的 `family` 后有 **2 字节对齐填充**，`node` 在偏移 4、`port` 在偏移 8 |
| `skyward/src/cellular.rs` **（新）** | 拨号编排：发现 modem → 查 SIM（`QMI_UIM GetSIMStatus`）→ `PIN_REQUIRED` 时 `EnterPIN`（方案 3，小米「SIM 卡安全防护」落在这里）→ `QMI_WDS StartNetworkInterface` 拨号 → `GetCurrentSettings` 取地址 → 配到 rmnet 接口 |
| `skyward-net/src/iface.rs` | 新增 `configure_metric`（带 metric 的默认路由）、`add_ipv6` / `add_ipv6_route`（rtnetlink——ioctl 只懂 IPv4） |
| `skyward/src/main.rs` | CLI 子命令 `recovery cellular --apn ctnet [--pin X]` |
| `devices/odin/odin.toml` | `[modem] reprobe` 段；`modules.load` 补上 rmnet 四模块（`rmnet_ctl`/`core`/`shs`/`offload`，须在 IPA 重探测之前加载） |

**设计要点：**

- **与 Wi-Fi 不打架**：cellular 的 DNS 写独立的 `/run/cellular-dns`，不覆盖 Wi-Fi 的 `/run/wlan-dns`；默认路由用 `rt_metric 601`（内核 `rt_metric` 是「metric 加一」），让 Wi-Fi 的路由在两者都在时保持优先；解析器两个文件都读，Wi-Fi 没有服务器时 cellular 的才被听到。
- **IPv6**：`GetCurrentSettings` 的请求掩码发满 `u32::MAX` 一次取回双栈（原先声明 4 字节却只发 1 字节，等于什么都没请求，已修）；IPv6 用 TLV `0x25`（地址 + 前缀长度）/ `0x26`（网关）/ `0x27`（DNS），地址与默认路由经 rtnetlink 配置。
- **SIM PIN（方案 3）**：`sim()` 读到 `PIN_REQUIRED` 时，用调用方传入的 PIN 走 `QMI_UIM EnterPIN`，等卡注册就绪再拨。方案 b（读 keystore 里存的 PIN 自动解锁）留作增强——实测 PIN 是 keystore 加密的（`PinStorage_longTerm_ua_key`，凭据门控），要另写 Keystore2 客户端。

**真机验证状态：** QRTR 传输与 modem 节点发现在真机上已验证（node 5 的 DMS/NAS 有应答）；但 modem 子系统在 recovery 里卡在 `OFFLINING`（它由 XBL 加载，recovery 没有触发其启动的机制），UIM/WDS 尚不应答，拨号停在 WDS 一步。详见 `devices/odin/README.md`。

### 2.7c 蜂窝数据交付路径与 GitHub token（2026-12-20）

§2.7b 那条 QMI 拨号路径不是交付路径（modem 在 recovery 里起不来）。交付的是
外部 provider（见 `README.md` / `FEATURES.md` / `docs/CELLULAR.md`），UI 侧新增：

- `skyward-ui/src/app/cellular.rs` **（新）** —— 移动数据页：开关、状态与详情；
  运营商名按「PLMN 查表 → `spn` → PLMN 数字」取（`carrier()`），因为 modem 的
  `operator` 文本在本机是非法 UTF-8。
- `skyward/src/mobile.rs` **（新）** —— provider 守护进程 socket 客户端与关→开状态机。
- `skyward-net/src/http.rs`、`github.rs`、`magisk.rs`、`download.rs` ——
  `SKYWARD_GITHUB_TOKEN` 编译期注入（`option_env!`），有 token 时加
  `Authorization: Bearer`，避免共享运营商地址的匿名速率配额被花掉。token 只在
  本地构建生效，CI 不设该变量，且 workflow 有一道「拒绝携带 token 的二进制」门禁。
- `devices/odin/magisk-runtime/` **（新）** —— 打进 ramdisk 的 Magisk 运行时
  （恢复模式启动后复制到 `/data/adb/magisk`）。
- `devices/odin/pack/{build,odin_pack}.py` —— 打包入口：provider
  （`SKYWARD_ODIN_PROVIDER`）、modem_loader、magisk 运行时与补丁。

### 2.8 其它

| 位置 | 内容 |
|------|------|
| `skyward/src/main.rs` | Magisk CLI、WLAN CLI、logcat、keymaster 诊断子命令（`kmhidl` 等，用于联调） |
| `skyward/src/services.rs` / `secure.rs` / `decrypt.rs` | 服务启动顺序、解密链路配合 |
| `skyward-info` / `skyward-programs` / `skyward-sys` | 版本属性、程序命名、ueventd 等小适配 |
| `skyward-ui` 导航/设置 | Magisk 页入口、振动强度 |

### 2.8 调试打印清理

已去掉 UI 循环中临时的 `effect` / `install` / `frame` / `merge` / `screenshot` 计时 `eprintln`。CLI 子命令的 `println` 保留（诊断用）。

---

## 3. 未纳入 git 的内容

| 路径 | 原因 |
|------|------|
| `*.img` / `out/` | 构建产物 |
| `target/` | Rust 中间文件 |
| stock `boot.img`、系统 `libs/` | 机型 dump，体积大且有版权限制 |
| `mobile_data_odin/`（provider 源码与 `.apn*` 构建） | 工作区专属，独立于本仓库；`build.py`/`odin_pack.py` 以 `SKYWARD_ODIN_PROVIDER` 指向它打包 |
| `I:\MiMo\mix4-twrp\*` 调试脚本 | 一次性补丁/抓包，不参与正式打包 |

---

## 4. 与上游合并时注意

1. **`fstab.rs` / `hidl.rs` / crypto** 与上游解密路径可能冲突 — 合并后必须在真机上重测 DE/CE。  
2. **`main.rs`** 体积大（CLI 扩展），冲突时按子命令拆开解决。  
3. **`locales`** 上游若新增语言，需补 `one_click_alpha` 等键。  
4. **`devices/odin/`** 为新增目录，一般无冲突。  
5. 合并后跑：`cargo ndk -t arm64-v8a -P 30 build --release -p skyward`，再 `python devices/odin/pack/build.py`。
