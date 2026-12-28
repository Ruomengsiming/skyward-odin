# AERA cellular provider (C++)

> ## ⚠ 适用范围（先读）
>
> | 项 | 值 |
> |---|---|
> | 设备 | **仅小米 MIX 4**（odin / SM8350 / 2106118C，serial `7395f737`） |
> | 原厂系统 | **`OS1.0.8.0.UKMCNXM`**（`devices/odin/odin.toml` 的 `[stock] version`） |
> | 内核 | **`5.4.259-qgki-g8cc268997371`**（vermagic，与 `modem_loader.ko` v1.1 一致） |
> | NDK 目标 | `aarch64-linux-android33`，静态链接 |
>
> **不可直接移植到别的机型。** AERA 公共树里**没有 SM8350 树**（`docs/CELLULAR.md` §6.49），
> 下面这些值都是本机实测出来的，换机必须重新测量：IPA endpoint **1**、pipes **2/20**、
> DPM 硬件行 `{4,1,2,20}`、`IFLA_RMNET_FLAGS = 0xbc000071/0xffffffff`、蜂窝默认路由
> metric **30000**、rmnet 模块集 `rmnet_ctl/core/offload/shs`（odin 没有 `ipanetm`）。
> 换到有 remoteproc 的机器（如 AERA 的 peridot/SM8550）根本不需要 `modem_loader.ko`。

AERA 的移动数据守护进程：modem 上电、QMI 拨号、IPA 数据通路、网络监控。
由 `aera-cellular-launch.sh` 启动（设置 `ro.aera.boot=1` 后 exec 本程序）。

---

## 构建说明（必读，否则会静默失败）

```bash
cd providers/aera
# 需要 NDK r29（可用 NDK_ROOT / REPO_ROOT 覆盖路径）
./build.sh
# 产物：out/aera-cellular-provider
```

| # | 需知 | 说明 |
|---|---|---|
| 1 | **必须在 WSL 里跑，但用的是 Windows 的 NDK 包装** | `build.sh` 调 `…/prebuilt/windows-x86_64/bin/aarch64-linux-android33-clang++`，它内部 exec `clang.exe`。Linux prebuilt 没有 `bin/`（无 clang），所以只能走 Windows prebuilt + WSL interop |
| 2 | **`--sysroot` 和每一个源码/输出路径都必须是 Windows 形式**（`F:/...`） | 传 `/mnt/f/...` 给 `clang.exe` 会**静默解析为空**——不报错、不产出。`build.sh` 里的 `to_win()` 就是干这个的 |
| 3 | **不要加 `-lpthread` / `-ldl`** | Android/bionic 里它们合并在 `libc` 内，没有独立的 `libpthread.a`/`libdl.a`，加了链接必失败。`clang++ -static` 会自动链 `libc++_static.a` |
| 4 | 链接参数固定为 `-static -O2 -std=c++20` | 产物必须是**完全静态**的 aarch64 ELF：`readelf -d` 应显示 `There is no dynamic section`。recovery 里缺 `libnetutils.so`、`libhardware_legacy.so` 等库，动态链接的厂商守护进程起不来 |
| 5 | 运行期还需要 `modem_loader.ko` | provider 靠 `finit_module` 加载它来拉起 MSS（`session.cpp:531`）。仓库里用的是 `devices/odin/modem_loader.ko`（**v1.1，7,592 B**，带 `__cfi_check`、vermagic 匹配）。加载失败会回退写 `/sys/kernel/boot_adsp/boot`，但该节点**只拉 ADSP** |
| 6 | 要开机自启，`odin.toml` 的 `[[service]]` 必须在位 | 缺了它 provider 不会自己起来，镜像里虽然有二进制也没用 |

已验证的预编译产物：`aera-cellular-provider.apn13`（约 8.5 MB，静态，真机跑通）。

构建过程的完整记录见工作区 `E:\MiMoProject\mix4-twrp\aera_port_build_report.md`。

---

## 打包进镜像

```powershell
$env:SKYWARD_ODIN_PROVIDER='<repo>\providers\aera\aera-cellular-provider.apn13'
$env:SKYWARD_ODIN_MODEM_LOADER='<repo>\devices\odin\modem_loader.ko'
& $env:MIMO_PYTHON devices\odin\pack\build.py
```

`build.py` 会把二进制放到 ramdisk `system/bin/aera-cellular-provider`，
同时打包 `aera-cellular-launch.sh` 和 `modem_loader.ko`。
**两个变量都必须显式设置**（2026-12-29 起）：不设 `SKYWARD_ODIN_MODEM_LOADER`
就不打包 `.ko`——纯 Rust 构建正是如此（它持 `/dev/subsys_modem` fd，不需要模块），
但 provider 的 `Module()` 没有 `.ko` 就只能落到只拉 ADSP 的 boot trigger，modem 起不来。

## 与 skyward 的关系

`odin.toml` 的 `[[service]]` 定义了 provider 服务（跑 launch.sh）。
provider 存在时 skyward **不启动 modem**（main.rs 的存在性检查）——
provider 自己用 `modem_loader.ko` 启动，拒绝接管别人启的 modem。

## 关键源文件

| 文件 | 行数 | 职责 |
|---|---|---|
| `session.cpp` | ~1160 | StartModem / BringUp / DataPath / WatchNetwork |
| `runtime.cpp` | ~440 | QMI 客户端、IPA ioctl、netlink、`Module()`（`finit_module`） |
| `daemon.cpp` | ~290 | 进程入口、Worker 线程、socket 服务 |
| `runtime.hpp` | ~170 | 常量、结构体、声明 |
| `qmi.hpp` | ~175 | QMI TLV 编解码 |
| `nr.hpp` | ~80 | NAS 注册状态解析 |
| `sim.hpp` | ~97 | SIM 卡状态 |
| `aera_mobile/client.hpp` | ~78 | 移动数据页（skyward UI）的客户端 |
