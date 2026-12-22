![Skyward Recovery](assets/hero.jpg)

# Skyward

[English](README.md) | 简体中文

Skyward 是使用 Rust 编写的 recovery，从零开始编写。

<p align="center">
  <img src="assets/home.png" width="30%" alt="首页">
  <img src="assets/settings-dark.png" width="30%" alt="深色模式下的设置">
  <img src="assets/time-zone.png" width="30%" alt="时区">
</p>

## 功能

### 双系统

![一台手机可以安装两个系统](slides/zh-CN/out/01-dual-boot.png)

![切换系统只改写两个分区](slides/zh-CN/out/02-dual-boot-partitions.png)

第二系统的安装包格式和启动过程见下文的[双系统的工作方式](#双系统的工作方式)。

### 解密

![用锁屏图案或密码解密 data 分区](slides/zh-CN/out/03-decrypt.png)

### 安装

![从三个来源安装四种安装包](slides/zh-CN/out/04-install.png)

刷机包的安装脚本可以使用 `7za` 和 `zstd`，支持刷入 super 镜像使用 zstd 压缩的第三方 ROM；`unzip -p` 边解压边输出镜像。安装脚本还可以使用 `avbctl` 关闭验证启动的校验，使用 `resetprop` 读取和设置属性。

分区镜像按内容识别：boot、init_boot、vendor_boot、recovery、dtbo、vbmeta 和整个 super 的镜像各自刷入对应的分区；包含 erofs、ext4 或 f2fs 文件系统的镜像可以刷入当前槽位在 super 中的任何一个逻辑分区，刷入前这个逻辑分区会调整为镜像的大小，和 fastbootd 的做法相同。内容无法识别的镜像按文件名刷入同名的分区，例如 `modem.img` 刷入 modem，这个分区必须在两个槽位各有一份，或者是 super 中的逻辑分区。文件名取第一个点之前的部分，并去掉槽位后缀，所以 `system_a.sparse.img` 对应 system。adb sideload 发送的镜像没有文件名：内容无法确定分区的时候，选择分区的页面会列出所有可以刷入的分区，由你选择之后再刷入。选择分区的页面显示每个分区的容量，容纳不下镜像的分区不能选择。sparse 格式的镜像在刷入时展开。系统更新尚未合并的时候，暂不刷入 super 和其中的逻辑分区。

### 在线更新

![系统和 Skyward 都能在线更新](slides/zh-CN/out/05-updates.png)

### 备份和恢复

![系统、应用、照片和 IMEI 都可以备份](slides/zh-CN/out/06-backup.png)

### 文件管理

![在 Skyward 中管理手机里的文件](slides/zh-CN/out/07-files.png)

### 终端

![手机上就能运行 root shell](slides/zh-CN/out/08-terminal.png)

### 连接电脑

![用数据线连接电脑，传文件和刷写分区](slides/zh-CN/out/09-computer.png)

### 清除数据

![每一项都写明会清除哪些内容](slides/zh-CN/out/10-wipe.png)

### 替换原厂 recovery

![系统发来的请求，Skyward 照常处理](slides/zh-CN/out/11-requests.png)

### 搜索

![输入拼音首字母，就能找到功能](slides/zh-CN/out/12-search.png)

### 高级

![系统出了问题，可以先在这里修复](slides/zh-CN/out/13-tools.png)

### 关于本机

![电池剩余容量和充电循环都能查看](slides/zh-CN/out/14-specs.png)

### 其他功能

- 重启到系统、recovery、fastboot、bootloader 和 EDL，切换启动槽位
- 浅色和深色模式
- 15 种语言：简体中文、繁體中文、English、Türkçe、Русский、Українська、Español、Português (Brasil)、Bahasa Indonesia、Tiếng Việt、Deutsch、Français、Italiano、Polski 和日本語。系统语言在这些语言之中时，Skyward 启动后使用系统语言，其他情况使用英文

### 没有系统时

![super 中没有系统，也能装回一个系统](slides/zh-CN/out/15-no-system.png)

## 支持的机型

| 机型 | 代号 | 测试的系统版本 |
| --- | --- | --- |
| 小米 MIX 4 | `odin` | OS1.0.8.0.UKMCNXM（Android 14） |
| 小米 17 Ultra | `nezha` | OS4.0.4.0.XPACNXM（Android 17） |
| 小米 13 Ultra | `ishtar` | OS3.0.308.0.WMACNXM（Android 16） |
| REDMI K60 Pro | `socrates` | OS4.0.0.24.XMKCNXM（Android 17） |
| 小米 15 Pro | `haotian` | OS3.0.309.0.WOBCNXM（Android 16） |

### 🚧 施工中

这些机型的镜像按照各自的原厂固件构建，还没有在真机上试过。屏幕、触摸、WLAN 和振动已经配置好。解密 data 分区所需的程序由 Skyward 在手机上从已安装系统的 init 脚本和服务描述中读出，每个机型的读取结果都用原厂固件核对过，这些程序在这些机型上的运行情况还没有验证。

| 机型 | 代号 | 构建所用的系统版本 |
| --- | --- | --- |
| 🚧 小米 13 | `fuxi` | OS3.0.309.0.WMCCNXM（Android 16） |
| 🚧 小米 13 Pro | `nuwa` | OS3.0.312.0.WMBCNXM（Android 16） |
| 🚧 小米 14 | `houji` | OS4.0.2.0.XNCCNXM（Android 17） |
| 🚧 小米 14 Pro | `shennong` | OS3.0.309.0.WNBCNXM（Android 16） |
| 🚧 小米 14 Ultra | `aurora` | OS3.0.308.0.WNACNXM（Android 16） |
| 🚧 小米 15 | `dada` | OS4.0.4.0.XOCCNXM（Android 17） |
| 🚧 小米 15 Ultra | `xuanyuan` | OS3.0.314.0.WOACNXM（Android 16） |
| 🚧 小米 17 | `pudding` | OS4.0.4.0.XPCCNXM（Android 17） |
| 🚧 小米 17 Pro | `pandora` | OS4.0.4.0.XBLCNXM（Android 17） |
| 🚧 小米 17 Pro Max | `popsicle` | OS4.0.4.0.XPBCNXM（Android 17） |
| 🚧 小米 17 Max | `byron` | OS3.0.310.0.WAFCNXM（Android 16） |
| 🚧 REDMI K80 | `zorn` | OS3.0.309.0.WOKCNXM（Android 16） |
| 🚧 REDMI K80 Pro | `miro` | OS3.0.305.0.WOMCNXM（Android 16） |
| 🚧 REDMI K90 | `annibale` | OS3.0.307.0.WPKCNXM（Android 16） |
| 🚧 REDMI K90 Pro Max | `myron` | OS4.0.4.0.XPMCNXM（Android 17） |
| 🚧 REDMI K90 Ultra | `warsaw` | OS3.0.309.0.WHPCNXM（Android 16） |
| 🚧 REDMI K100 Pro | `athens` | OS4.0.4.0.XPICNXM（Android 17） |
| 🚧 REDMI K100 Pro Max | `songyuan` | OS4.0.4.0.XGNCNXM（Android 17） |

## 本 fork 新增

本 fork 包含小米 MIX 4（`odin`）的完整适配，并已在真机上端到端验证：

- **Keymaster HIDL 机型的解密。** 上游 Skyward 只讲 KeyMint AIDL，即小米 13 /
  REDMI K60 Pro 及之后机型的路径；更早的机型（小米 12 及之前，含 MIX 4）vendor
  分区里仍是 Keymaster 4.1 HIDL，`keymaster_hidl.rs` 与 `keyservice.rs` 补上了
  这条路，并按手机的 VINTF 清单自动二选一。DE 与 CE 在这条路上都能解开。
- **Magisk 双槽链路。** MIX 4 没有 recovery 分区（recovery-as-boot）：boot_a
  放带 Magisk 的系统，boot_b 放 Skyward。一键安装 / 卸载（稳定版与 Alpha 双通道，
  `magisk.db` 预授权 shell）保持两槽一致；自带的 `skyward_slot` 模块在系统重启到
  recovery 时把启动槽切到 boot_b。
- **MIX 4 硬件适配**：WLAN 固件（`amss.bin` 等，缺了加载 Wi-Fi 会把内核打挂）、
  AW8697 触觉、USB 充电电流修复、`fstab.default` 与 gatekeeper 服务接线。
- **蜂窝数据 —— 真机端到端验收通过（2026-12-20）。**
  `aera-cellular-provider` 守护进程（`mobile_data_odin/`）独占 modem、QMI、
  数据呼叫与 `rmnet_aera`。首次 connect 时 `finit_module
  /system/bin/modem_loader.ko` 把 MSS 拉到 `ONLINE`，再走 WDS IPv4 会话，
  创建 `rmnet_ipa0` → `rmnet_aera`（mux 1）并配置地址/网关/DNS。验收
  A2/A4/A5/A7 全过：`status.json` 报 `connected:true`（4G、APN `ctnet`）；
  关掉 WLAN 后 `toybox ping -c 5 223.5.5.5` **5/5、0% 丢包**，且
  `rmnet_aera` 的 `rx_bytes` 实增；双默认路由共存（wlan0 metric 0、
  `rmnet_aera` metric 30000），Wi-Fi 保持优先。控制 socket
  `/dev/socket/aera-cellular`，状态 `/tmp/aera-cellular/status.json`。
  provider 在时 `recovery cellular` CLI 正确拒绝拨号。Skyward 自带 QMI
  路径的注册/固件崩溃记录仍在
  [`docs/CELLULAR_HANDOFF.md`](docs/CELLULAR_HANDOFF.md) —— **交付路径是
  provider，不是该 CLI**。协议与验收细节见
  [`docs/CELLULAR.md`](docs/CELLULAR.md)。移动数据页显示运营商名时用的是服务
  网络的 PLMN（`46011` → 中国电信），不是 modem 自报的 operator 文本——后者
  在本机不是合法 UTF-8（显示为乱码）。SIM 的 `EF_SPN` 本应优先，但本机 modem
  拒绝这条 UIM 读文件请求（QMI 48），所以最终显示的是 PLMN 查表结果。PLMN 与
  接入制式在数据关→开的循环里保留：它们描述的是当前服务小区，关掉数据呼叫
  并不会改变这件事。
- **适配指南** [`docs/ADAPT_PROMPT.md`](docs/ADAPT_PROMPT.md)：探测优先的清单——
  用户只给机型、插上 ADB，就能推出 `devices/<codename>.toml`；GKI 5.10+ 机型
  优先 KernelSU（其余回退 Magisk），KeyMint 与 Keymaster HIDL 由 VINTF 清单判定，
  并附完整功能点与验收清单。
- **源码构建自包含**：解密与 Wi-Fi 依赖的 20 个系统 so 已收进
  `devices/odin/libs/`（全部 AOSP 许可），clone 下来只需再提供一个 stock
  `boot.img` 就能出镜像。

### 真机截图

手机上的实拍，不是页面的渲染图：

<p align="center">
  <img src="assets/odin/home.png" width="22%" alt="主页：小米 MIX 4 上的 Skyward 各功能，移动数据已连接">
  <img src="assets/odin/mobile-data.png" width="22%" alt="移动数据页：运营商、信号、APN 与地址">
  <img src="assets/odin/magisk.png" width="22%" alt="Magisk 页：/data/adb 下的构建与它的各模块，各带一个开关">
</p>

主页标明了它运行在哪台手机上——小米 MIX 4，`odin`，OS1.0.8.0.UKMCNXM——
WLAN 已连接、**移动数据**已连接，搜索框下是本 fork 的各功能：安装、备份、
恢复、挂载、解密、清除数据、高级与设置。移动数据页是 fork 在 recovery 里
新增的那条链路：4G 已连接、中国电信、信号、APN `ctnet` 与分到的地址、网关
与 DNS。Wi-Fi 与它同时保持在线。Magisk 页是 fork 管理 root 的地方：
`/data/adb` 下的构建（这里是一个 alpha 构建，其所属渠道已称它为最新）、
旁边的一键安装与把 Magisk 卸载掉，再下面是它带的模块——ADB & Fastboot for
Android NDK、LSPosed、Shamiko 与 Skyward Slot Switch——各带一个开关。关掉
一个是在下一次启动生效，不是点下去立刻变。

## 带 GitHub token 构建

`skyward-net` 在构建时带了 `SKYWARD_GITHUB_TOKEN` 的话，给 GitHub 请求加
`Authorization: Bearer` 头。这样手机即使走在运营商共享地址后面，也不用花那个
地址的匿名速率配额（配额按 token 所属账号计）：

```sh
SKYWARD_GITHUB_TOKEN=ghp_… cargo build --release -p skyward
```

token 在**编译期**读取（`crates/skyward-net/src/http.rs` 的
`option_env!("SKYWARD_GITHUB_TOKEN")`），只存在于构建出的二进制里。它不是本
仓库的 secret，也不会进 CI：workflow 不设这个变量，另有一道门禁扫描构建产物，
一旦二进制里带着 token 就让构建失败——所以带 token 的构建只能是本地构建。请
不要提交构建产物，也不要提交任何含 token 值的文件。

## 安装 Skyward

Skyward 需要已解锁的 bootloader。从 [Releases](https://github.com/kirklin/skyward/releases) 下载对应机型的 zip，每个文件都标有机型和代号，例如 Xiaomi 17 Ultra (nezha)。使用 `SHA256SUMS` 核对并解压之后，在手机处于 fastboot 模式的时候，把其中的镜像刷入当前运行槽位的 recovery 分区：

```sh
unzip skyward-v0.6.1-nezha-OS4.0.4.0.XPACNXM.zip
fastboot flash recovery skyward-v0.6.1-nezha-OS4.0.4.0.XPACNXM.img
fastboot reboot recovery
```

小米 MIX 4（`odin`）没有 recovery 分区——Skyward 是完整的 boot 镜像，刷到
**不跑系统**的那个槽（通常是 `boot_b`）：

```sh
fastboot flash boot_b skyward-odin.img
fastboot set_active b
fastboot reboot recovery
```

之后连接 WLAN，就可以在“设置”的“Skyward 更新”页面更新到最新版本，也可以在 Skyward 自己的“安装”页面安装解压出来的新版镜像。打开 **自动重新刷入 Skyward** 之后，系统更新或者刷机包覆盖 recovery 分区的时候，Skyward 会重新刷回这些分区。

Skyward 中的 adb 是 root shell，手机上无需授权：手机处于 recovery 的时候，任何人拿到手机和数据线都能访问其中的存储。在“设置”中关闭 **adb 调试** 之后，adb 不再开启，重新启动后仍然保持关闭，直到再次开启；`adb sideload`、文件传输和 fastboot 在关闭之后照常使用。

## 双系统的工作方式

Skyward 可以在手机自身分区中的系统旁边安装第二系统，主系统是 HyperOS 或者第三方 ROM 都可以，并在首页的“双系统”中切换。第二系统的根文件系统是 data 分区中的一个文件，文件系统不能移动或删除它，Skyward 直接通过分区读写其中的内容；两个系统的启动镜像保存在另一个这样的文件中。切换系统只改写下次启动槽位的 boot 和 init_boot 分区，每一步都先记录在 /metadata 中，切换过程中断电的话，Skyward 下次启动时会完成这次切换。vendor_boot、dtbo、recovery、vbmeta、固件和 super 都保持不变，第二系统使用主系统的 vendor_boot 和 dtbo 启动。

其他操作写入启动分区之前，Skyward 会先把主系统的启动镜像写回：安装、切换启动槽位、fastboot、恢复出厂设置，以及备份或恢复启动分区。系统更新尚未合并的时候，暂不切换到第二系统；备份 data 分区的时候不包含第二系统。

第二系统的安装包是 zip 文件，和其他安装包一样在“安装”页面安装：

| 文件 | 内容 |
| --- | --- |
| `system.toml` | `id`、`name`、`version` 和 `filesystem`；`init` 是根文件系统中第一个运行的程序，默认为 `/sbin/init`；`minimum` 是根文件系统至少需要的空间，单位为字节 |
| `boot.img` | bootloader 启动的内核 |
| `rootfs.img` | 根文件系统的镜像，格式为 `filesystem` 指定的文件系统 |
| `init_boot.img` | 只有自带第一阶段 ramdisk 的系统需要 |

没有自带 init_boot 镜像的系统，从 Skyward 生成的 init_boot 镜像启动。其中的程序按照主系统第一阶段的方式加载第一阶段的内核模块，包括模块之间的软依赖和内核命令行中给模块的参数，然后在 data 分区中找到根文件系统，挂载之后运行其中的 `init`。启动过程中出现任何错误，这个程序都会进入 Skyward，和主系统启动失败时进入 recovery 一样：它在 misc 中留下原因，把当前槽位 recovery 分区中的 ramdisk 按照 bootloader 启动 recovery 时内核解包的方式解包到自己的 ramdisk 上，然后交给 Skyward 的第一个程序运行，所以无论 bootloader 怎样处理重启，都能进入 Skyward。Skyward 显示原因；用户在“双系统”中切换之前，下次启动的仍是第二系统。启动长时间没有进展时，这个程序改为重启到 recovery；交给第二系统之前手机重启的话，下次启动时它会在 misc 中看到同样的请求，先进入 Skyward。两种方式都无法进入 Skyward 时，手机停留在出错的地方，不会反复启动同一个系统。自带第一阶段 ramdisk 的系统可以运行 Skyward 放在 `/skyward/map` 的程序，它把根文件系统映射为块设备，并输出设备节点的路径。每次切换到第二系统，Skyward 都用自己带的程序写入第二系统的 init_boot 镜像，所以更新 Skyward 以后，第二系统也用新的程序启动。

正在运行的系统也可以请求切换：在 misc 中写入 `boot-recovery` 和 `--switch_system=installed`，或者 `--switch_system=` 加上第二系统的 `id`，然后重启到 recovery。bootloader 仍然启动这个槽位的话（小米 13 Ultra 连着 USB 线时可能这样），Skyward 的程序会在下次启动时在 misc 中看到这个请求，先进入 Skyward。

## 构建

Skyward 使用 `rust-toolchain.toml` 指定版本的 Rust 和它的 `aarch64-linux-android` 目标、Android NDK r29 和 [cargo-ndk](https://github.com/bbqsrc/cargo-ndk) 构建。recovery 服务针对手机构建，打包工具针对电脑构建：

```sh
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward
cargo build --release -p skyward-pack
```

第二系统启动时运行的第一个程序在任何动态库可用之前运行，因此构建为静态程序：

```sh
RUSTFLAGS="-C target-feature=+crt-static" cargo ndk -t arm64-v8a --platform 30 build --release -p skyward-system-init --target-dir target/system-init
```

打包工具从小米服务器上这个版本的完整更新包中取出原厂 recovery 分区，只读取这个分区所在的部分，并且按照设备配置文件核对 SHA-256：

```sh
target/release/skyward-pack stock --config devices/nezha.toml --out target/stock/nezha/recovery.img
```

然后在它的基础上构建镜像：

```sh
target/release/skyward-pack recovery \
  --stock target/stock/nezha/recovery.img \
  --binary target/aarch64-linux-android/release/skyward \
  --system-init target/system-init/aarch64-linux-android/release/system-init \
  --config devices/nezha.toml \
  --font resources/fonts/MiSansVF.ttf \
  --mono resources/fonts/KirkMono-Regular.ttf \
  --mono-license resources/fonts/KirkMono-OFL.txt \
  --out target/skyward-nezha.img
```

测试和代码检查在电脑上运行；只在手机上运行的代码按照手机目标检查：

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo ndk -t arm64-v8a --platform 30 clippy --workspace --all-targets -- -D warnings
```

名称以 `on_the_phone` 开头的测试会创建文件系统、挂载分区、设置加密密钥，这些操作只有手机能够完成。把一台已经进入 Skyward、数据分区已经打开的手机通过 adb 连接到电脑，`cargo ndk` 会把每个测试程序推送到手机上运行，测试逐个执行：

```sh
cargo ndk -t arm64-v8a --platform 30 test -p skyward -p skyward-block -p skyward-files -p skyward-install -p skyward-mtp -p skyward-vab on_the_phone -- --test-threads=1
```

`skyward-preview` 无需手机，在电脑上把页面绘制成 PNG 文件：每个页面完整绘制成长截图的样子，覆盖它可能处于的各种状态，另外还有触摸和动画过程中某些时刻的屏幕。`--lang` 按照地区代码选择语言，例如 `en` 或者 `zh-TW`：

```sh
cargo run --release -p skyward-preview -- target/preview --lang en
```

### 翻译

每种语言的文字是 `crates/skyward-ui/locales` 里的一个文件，以地区代码命名，例如 `tr.toml`、`pt-BR.toml`。`en.toml` 是参照文件，每条文字上方的注释说明它显示在哪里。构建时会读取全部文件，缺少某条文字，或者花括号里的名称和英文不一致，构建就会停止。

修正翻译时，直接修改对应语言文件里的文字。用 `skyward-preview --lang` 把页面按这种语言绘制出来检查效果：每绘制完一个页面，它会列出这个页面上显示不下的文字：`cut short in` 是以省略号结尾的文字，`set at 80% in` 是为了放进按键、按钮或滑动条而缩小了字号的文字，`past the edge in` 是超出屏幕的文字，`overlap in` 是互相重叠的两段文字。

## 许可证

[AGPL-3.0-or-later](LICENSE)
