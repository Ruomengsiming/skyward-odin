# modem_loader.ko

内核模块，`init_module` 里调 `subsystem_get_with_fwname("modem", 0)` 启动 modem PIL。
AERA provider 通过 `finit_module` 加载它（session.cpp:529-531）。

> **适用范围（2026-12-29）**：本模块**只为 provider 构建打包**（`SKYWARD_ODIN_MODEM_LOADER`
> 显式设置时 `build.py` 才装进镜像）。Rust 重构路径不再需要它——`main.rs` 直接持
> `/dev/subsys_modem` 的 fd 完成同一件事（PIL 拉起 + refcnt 保持），已端到端 A5 验证
> （`docs/CELLULAR_ROUTE.md` §2.5）。纯 Rust 镜像与 CI 产物里**没有**这个文件。

## 文件

| 文件 | 说明 |
|---|---|
| `modem_loader.c` | 14 行极简源码（init_module 直调，配 mkko.py 用） |
| `mkko.py` | 手工把 .o 包装成 .ko 的 ELF 构建器（硬编码 vermagic + CRC） |
| `modem_loader.simple.ko` | 由上述源码 + mkko.py 构建的产物（5000B，CRC 可能不对） |
| `../../devices/odin/modem_loader.ko` | **实际使用的版本**（7592B，v1.1，clang 构建，带 __cfi_check stub） |

## 实际使用的 v1.1 版本

`devices/odin/modem_loader.ko`（7592B）是 v1.1 版本：
- NDK r29 clang + kheaders（5.4.259-qgki）编译
- 带 `__cfi_check` stub（CONFIG_CFI_CLANG 下可用）
- workqueue 调用（避免 PIL 深栈 SCS 问题）
- vermagic 精确匹配 `5.4.259-qgki-g8cc268997371 SMP preempt mod_unload modversions aarch64`
- 源码已丢失，逻辑从 strings 逆推 = workqueue 里调 `subsystem_get_with_fwname("modem", 0)`

## 重编译（v1.1 版本）

需要 kheaders（从设备 `/sys/kernel/kheaders.tar.xz` 解出）：

```bash
# 编译 .o（NDK clang，aarch64）
clang -c -target aarch64-linux-android33 --sysroot=<ndk-sysroot> \
  -fno-stack-protector -fno-strict-overflow \
  -I<kheaders>/include -o modem_loader.o modem_loader.c

# 包装成 .ko（需要手填 CRC，从设备 vendor 模块读取）
# v1.1 的完整源码已丢失；mkko.py 是旧版的构建器
```

## 已知问题

- `mkko.py` 构建的 14 行版 CRC 为 `0x1E5B7AB7`，与运行内核不匹配（正确值 `0x894a26AE`）
- 14 行版无 `__cfi_check` stub，CONFIG_CFI_CLANG 内核下可能 panic
- v1.1 clang 版（7592B）在本设备实测可用（AERA backup 镜像验证）
