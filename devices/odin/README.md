# odin（Xiaomi MIX 4）适配包

| 项 | 值 |
|----|-----|
| 代号 | odin |
| 机型 | Xiaomi MIX 4 |
| SoC | Snapdragon 888+ |
| 分区布局 | A/B，recovery 在 **boot** 分区 |
| 槽位约定 | recovery = **B**，系统 = **A** |

## 目录

```text
devices/odin/
  odin.toml           # 设备描述（haptics / WLAN / keymaster / 服务）
  libs/               # 系统 so 快照（解密 + Wi-Fi 依赖，随仓库自带）
  magisk/             # Magisk 稳定版 30.7 boot-patch 工具
  magisk-alpha/       # Magisk Alpha 31100 boot-patch 工具
  pack/
    odin_pack.py      # boot 分区打包（gzip ramdisk + AVB footer）
    build.py          # 自动出镜像入口
  README.md           # 本文件
```

## 外部输入

| 环境变量 | 含义 | 默认 |
|----------|------|------|
| `SKYWARD_ODIN_STOCK` | stock `boot.img`（**不进 git**，从线刷包 payload 或真机导出） | `E:\小米MIX4刷机\payload-dumper-go_64\img\boot.img` |
| `SKYWARD_ODIN_LIBS` | recovery 所需系统 so | **仓库自带** `devices/odin/libs`（一般无需设置） |
| `SKYWARD_ODIN_OUT` | 输出镜像 | `out/skyward-odin.img` |

`libs/` 为 20 个 AOSP 许可（Apache-2.0 / MIT / Unicode）的标准系统库
（keymaster@3.0/4.0/4.1、libhidlbase、libbinder、libkeymaster_*、libicu*、
libxml2 等），解密与 Wi-Fi 的运行依赖都在里面，clone 下来即可直接打包。

## 构建

```bash
cargo ndk -t arm64-v8a -P 30 build --release -p skyward
python devices/odin/pack/build.py
```

## 已知要点

- **fstab：** `fstab.default`（非 `fstab.qcom`）
- **解密：** Keymaster 4.1 HIDL + QSEE；见 `docs/CHANGES.md`
- **WiFi：** 必须先就位 `amss.bin` 等固件，否则 `fs_ready` 后 panic
- **Magisk：** UI/CLI 双通道一键安装写 `boot_a`
- **触觉：** AW8697，`scale_samples`，打开时拉 gain/vmax
- **蜂窝：** `recovery cellular --apn <APN> [--pin X]`；QRTR 用 `AF_QIPCRTR=42`
  （bionic 里 43 是 `AF_SMC`），`sockaddr_qipcrtr` 的 `family` 后有 2 字节填充。
  与 Wi-Fi 分开 DNS（`/skyward/run/cellular-dns`）和路由 metric（601），互不抢占。
  **当前卡点：** modem 由 XBL 加载、recovery 无触发机制，子系统停在 `OFFLINING`，
  UIM/WDS 不应答——需先让它完全起来（见 `docs/CHANGES.md` 2.7b）

更完整的改动清单见 `docs/CHANGES.md`，适配方法见 `docs/ADAPTATION.md`。
