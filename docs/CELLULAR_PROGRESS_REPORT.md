# MIX 4 (odin) Skyward 蜂窝适配 — 进度报告

> 日期：2026-12-15  
> 设备：Xiaomi MIX 4 (odin / SM8350)，adb `7395f737`  
> 目标：`recovery cellular --apn ctnet` → IP → `rmnet_data*` → 真实连接  
> 状态：**未达成验收**；设备已从 adb 掉线，本报告为断点存档

---

## 1. 验收结果（最后实测）

| 检查项 | 结果 |
|--------|------|
| `recovery cellular --regstate` | ✅ `sim=Ready REGISTERED CDMA_1X_EVDO` |
| `NAS 0x24` state | ✅ **1 = REGISTERED**（CS） |
| `recovery cellular --apn ctnet` | ❌ `QMI_ERR_70` / **err=0x46** |
| `rmnet_data*` / IP | ❌ 无 |
| modem (recovery) | ✅ ONLINE（`start_modem.ko`） |
| IPA (recovery) | ✅ ONLINE + `rmnet_ipa0` |
| enl2 崩溃 | ✅ IPA 起来后 dial 不再必崩 |

**0x46 根因线索（本轮核心发现）：**

`NAS 0x24` TLV01 = `01 02 01 02 01 08`（6 字节）：

| 字节 | 含义 | 值 |
|------|------|-----|
| 0 | srv_status（CS） | **1 REGISTERED** |
| 1 | **true_service_status（PS/分组）** | **2 SEARCHING** ← 卡点 |
| 2 | preferred_data_path | 1 |
| 3–5 | rat/band 等 | `02 01 08` |

CS 已注册，**分组业务从未附着** → `WDS 0x20` 一律 0x46。  
空 APN / profile / 系统同款 TLV 全部 0x46；`0xa2` 我们始终 err 0x03（系统 SUCCESS）。

---

## 2. 已打通的 recovery 蜂窝链路

### 2.1 拉起 modem（CFI 安全，关键）

自写 `modem_loader.ko` 会因 **CONFIG_CFI_CLANG** 调用内核函数时 panic。

**可用方案 `start_modem.ko`：**
1. 拷贝 flat 路径 `/vendor/lib/modules/adsp_loader_dlkm.ko`
2. 改 `.rela.text` 中 ADR/ADD addend `0x2d7`("adsp") → `0x22f`("modem")  
   （r_offset 0x604 / 0x608 / 0x64c / 0x650）
3. 模块名改为 `start_modem`（**modinfo 与 `this_module` 都要改**）
4. `rmmod adsp_loader_dlkm` → `insmod start_modem.ko`
5. `echo 1 > /sys/kernel/boot_adsp/boot`
6. 等 `subsys8` → **ONLINE**，QRTR 出现 DMS

源码/脚本：`E:\MiMoProject\mix4-twrp\patch_adsp.py`、`start_modem.ko`

### 2.2 IPA（否则 dial 必 enl2 崩）

- modem ONLINE 后 `ipa_fws` 常为 OFFLINING
- `/sys/class/firmware/` 出现 `ipa_fws.b0x` 时，列出/等待即可完成加载
- 成功标志：`ipa_fws` ONLINE + **`rmnet_ipa0` 存在**
- **无 IPA 时 dial → enl2_dl SSR**

### 2.3 CS 注册到 state=1

```
prep:  UIM 0x38 (USIM AID) + NAS 0x33 LTE + 0x44 PLMN 46011 + 0x45 bind
       （必须与后续查询同一 socket）
mode:  DMS 0x2e mode1 → mode0（系统路径；5→0 易崩）
arm:   NAS 0x02 / 0x70 / 0x03(18 TLV) / 0x75 / 0xcc / 0x4d
       EAGAIN 重试；0x4d TLV 0x27 翻到 01 = 订阅就绪
结果:  0x24 state=1；0x31 扫描 n=43 成功；官方 --regstate REGISTERED
```

### 2.4 仍失败

- `WDS 0x20` → 0x46（true_service=2 期间）
- `WDS 0xa2` → err 0x03（系统 dial 窗口为 SUCCESS）
- PLMN 0x44 末字节系统用 `0c`，我们多用 `08`

---

## 3. 系统 dial 窗口对照（14:21:57）

系统成功 `WDS 0x20` 前发送（我们已部分复现仍 0x46）：

- `NAS 0x44` PLMN 末字节 **`0c`**
- `NAS 0x41` / `0x03` 变体 / `0x6c` 多条
- `WDS 0x4a` `010300000001`
- **`WDS 0xa2` SUCCESS**（我们 0x03）
- `WDS 0xaf`；`0x4d` + `01010004`/`01010006`
- `0x22`；profile 扫 `0x2a/0x2b`
- `0x20` form1（`16=3`+APN）与 form2（`16=0`）

---

## 4. 设备恢复后建议顺序

1. **确认 USB/adb**（当前 `7395f737` 不在线）
2. 进 recovery，push 工具（见 §5）
3. `start_modem.ko` + `boot_adsp` → modem ONLINE  
4. 等 IPA → `rmnet_ipa0`，并 `ifconfig rmnet_ipa0 up`
5. prep + mode1→0 + arm → 确认 `--regstate` REGISTERED
6. **攻 PS**（true_service 2→1）：
   - LTE 专用 `0x32`/`0x33` 附着 TLV
   - mode0 后确认 mode_pref 仍为 `0x0010`
   - UIM `0x39` 双 AID（系统 port77 行为）
   - 心跳 `0x41/43/4f/63/6c` + 长轮询 0x24 等 byte1=1
7. true_service=1 后立刻 `recovery cellular --apn ctnet`
8. 拨号前确保 `rmnet_ipa0` UP

**禁止：** unbind `subsys-pil-tz`（IRQ -16）；ONLINE 乱发 WDA；恢复期乱 recovery reboot（/tmp 会清空）

---

## 5. 关键产物路径

### 文档（已 push fork）
- `docs/CELLULAR_HANDOFF.md` §6.9–6.20b（完整实验记录）
- 提交：`3a04961` … `7b52d29` 等

### 工具（`E:\MiMoProject\mix4-twrp\`）

| 文件 | 用途 |
|------|------|
| `start_modem.ko` / `patch_adsp.py` | 拉起 modem（CFI 安全） |
| `modem_loader.c` / `mkko.py` | 自研 loader（CFI 下不可用，留档） |
| `scan_dial.c` | 同 socket bind + 等待 + 0x32/0x31 + dial |
| `dial_race.c` / `dial2.c` | 拨号后紧轮询 rmnet |
| `step3_min.sh` / `step5_dial.sh` | 最小 bring-up（无 slice_test） |
| `cycle_ps.sh` / `wait_ps.sh` / `heart.sh` | PS 附着实验 |
| `qmi_replay.c` / `qrtr_lookup` | 消息重放 / 端口发现 |
| `parse_tlvs.py` / `dial_window.py` | TLV / 系统 dial 窗口分析 |

### 设备侧常用命令

```sh
# 拉起 modem
rmmod adsp_loader_dlkm
insmod /data/local/tmp/start_modem.ko
echo 1 > /sys/kernel/boot_adsp/boot
# 等 ONLINE；再等 /sys/class/firmware/ipa_fws.* → rmnet_ipa0
```

---

## 6. 结论

| 里程碑 | 状态 |
|--------|------|
| recovery 内 modem ONLINE | ✅ |
| IPA + rmnet_ipa0 | ✅ |
| CS REGISTERED (state=1) | ✅ |
| PS 附着 (true_service=1) | ❌ |
| WDS dial / rmnet_data / IP | ❌ |

**唯一剩余卡点：PS/分组附着（true_service_status=2）。**  
设备重新上线后从 §4 第 6 步继续即可。
