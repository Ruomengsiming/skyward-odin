# AERA cellular provider (C++)

AERA 的移动数据守护进程：modem 上电、QMI 拨号、IPA 数据通路、网络监控。
由 `aera-cellular-launch.sh` 启动（设置 `ro.aera.boot=1` 后 exec 本程序）。

## 构建

```bash
cd providers/aera
# 需要 NDK r29（路径可用 NDK_ROOT 覆盖）
./build.sh
# 产物：out/aera-cellular-provider
```

依赖 NDK r29 的 `aarch64-linux-android33-clang++`（静态链接，aarch64）。

## 打包进镜像

```powershell
$env:SKYWARD_ODIN_PROVIDER='I:\...\out\aera-cellular-provider'
& $env:MIMO_PYTHON devices\odin\pack\build.py
```

`build.py` 会把二进制放到 ramdisk `system/bin/aera-cellular-provider`，
同时打包 `aera-cellular-launch.sh` 和 `modem_loader.ko`。

## 与 skyward 的关系

`odin.toml` 的 `[[service]]` 定义了 provider 服务（跑 launch.sh）。
provider 存在时 skyward **不启动 modem**（main.rs 的存在性检查）——
provider 自己用 `modem_loader.ko` 启动，拒绝接管别人启的 modem。

## 关键源文件

| 文件 | 行数 | 职责 |
|---|---|---|
| `session.cpp` | ~900 | StartModem / BringUp / DataPath / WatchNetwork |
| `runtime.cpp` | ~400 | QMI 客户端、IPA ioctl、netlink、Module() |
| `daemon.cpp` | ~300 | 进程入口、Worker 线程、socket 服务 |
| `runtime.hpp` | ~170 | 常量、结构体、声明 |
| `qmi.hpp` | ~200 | QMI TLV 编解码 |
| `nr.hpp` | ~80 | NAS 注册状态解析 |
| `sim.hpp` | ~100 | SIM 卡状态 |
