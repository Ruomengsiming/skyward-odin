# WLAN 分支说明：凭据存储的双层整合

本文记录本仓库在官方 Skyward 之外对 WLAN 做的改动、社区两个未合入 PR 的内容，
以及凭据（网络密码）为什么存两份、代价是什么。改动前的上游状态、改动后的行为，
以及以后 merge upstream 时会冲突的文件都在这里。

---

## 1. 上游官方路径（我们改之前的 Skyward）

| 方面 | 官方做法 |
|------|----------|
| WLAN 何时起来 | 只由 UI 驱动：`ui.rs` 的 `start_wlan()` 在页面上把开关打开时启动 `wlan::Worker`，开关关闭或离开时停掉。没有任何“开机自己起来”的路径。 |
| 网络密码存哪 | `/metadata/skyward/networks.json`（`settings.rs` 的 `NETWORKS`），0600、root 所有。`/metadata` 不需要解锁就能读，所以未解密时也在。 |
| 扫描与选网何时发生 | 只在 WLAN 页面显示时：`ui.rs:2652` 的 `self.app.screen() == Screen::Wlan && wlan_on && self.scanned_at.elapsed() >= SCAN_EVERY` 门控。页面不在前台就不扫、不选、不连。 |
| 密码的形态 | `networks.json` 里是完整的 `Saved`（ssid / security / password / hidden），与手机系统自己的 `WifiConfigStore` **不同口径**：安卓那套在 `/data/misc/wifi/WifiConfigStore.xml`，加密在 `/data/misc/apexdata/com.android.wifi/`。 |
| 未解密时能不能自连 | **不能。** 上游没有自启，也没有“页面不在也连”的逻辑，recovery 起来后必须有人点 WLAN 页面。 |

一句话：官方设计假设“有人看着屏幕”，因此不需要开机自连，也就不需要把密码放到
未加密分区上。

---

## 2. 社区的两个 PR（都已关闭，未合入）

| PR | 内容 | 状态 |
|----|------|------|
| #38 | 新增 `[wlan] auto`：开机把 WLAN 拉起来，不等页面。 | 已关闭，未合入。 |
| #46 | 新增 `[wlan] remember`，并把网络存到 **`/data/misc/wifi/skyward`**；注释写明“明文 PSK，与安卓 `WifiConfigStore` 同口径，文件 0600 且 `chown wifi`”。 | 已关闭，未合入。 |

两个方案各自的硬伤：

- #38 只解决了“谁把 WLAN 拉起来”，没解决“谁来提供密码”——没人开页面就没有网络可连。
- #46 把密码放到了**只有 data 分区解锁后**才读得到的地方。recovery 调试场景下
  data 通常还加密着、也没人输锁屏密码，于是 `remember` 的网络在那种启动里一条都读不到，
  自连照样不可能。

**本仓库的结论：两层都要。** 既要 PR #46 的安全性与隐私开关，也要保住
“data 未解密时也能自动连”这个能力。

---

## 3. 我们加了什么、为什么

### 3.1 `[wlan] auto`（来自 #38 的思路）

`crates/skyward-config/src/lib.rs` 的 `Wlan.auto`，默认 `true`：每次启动在后台线程上
把 WLAN 拉起来并自动选网，不再等 WLAN 页面。`false` 时把控制权交回页面开关（默认关闭）。

### 3.2 `[wlan] prefer` / `[wlan] networks`

- `prefer = "MyWiFi"`：该网络在范围内且有密码时优先于“信号最强的那个”。
- `networks = [{ ssid = "…", password = "…" }]`：配置里直接给密码，用于“这台 recovery
  从没连过任何网络”的首次启动。注意密码因此也进了镜像。

### 3.3 `[wlan] remember`（来自 #46 的开关，默认 `true`）

- `true`（默认）：正常保存密码，两层都写。
- `false`：**不写任何密码**；并且每次启动时把两层已存在的存储文件都删掉，写一条 kmsg：
  `wlan: remember is off; the passwords kept before are taken away, in N file(s)`。

这是“未加密分区上明文密码”这个代价的逃生门。

### 3.4 双层存储与读时合并

| 层 | 路径 | 权限 / 属主 | 何时可写 | 谁读 |
|----|------|-------------|----------|------|
| A（安全层） | `/data/misc/wifi/skyward/wifi` | `0600`，`chown wifi:wifi`（`WIFI = 1010`） | 仅 data 已解密 | 本 recovery（权限/属主与手机系统自己的 `WifiConfigStore` 同口径，但**文件格式是 skyward 自己的**，安卓不会解析它） |
| B（兼底层） | `<persist>/skyward-wifi` | `0600`，root | 始终（persist 未解密也能挂） | 本 recovery |

- **写**（`remember_password()`）：**总是写 B**，保证未解密时也记得住；**A 层可写时再写 A**，
  这样同一份密码也落在与系统同目录、同权限（0600 + `wifi` 属主）的地方，而不是只在
  persist 上有一份明文。注意 A 层的**文件格式是 skyward 自己的**（hex SSID + TAB + 明文
  PSK），安卓自己的 `WifiConfigStore` 不会解析它；同口径指的是目录、权限与属主。
  两层都用“写临时文件 → `fsync` → `rename` → `0600`”。
- **读**（`saved_passwords()`）：**先读 A，再用 B 补齐 A 没有的条目**（A 的条目优先，它是解锁后
  写入的、更新的）。两层都读不到就返回空表，不报错。
- **A 层可用性检测是“能不能写”，不是“目录存不存在”**：`/data/misc/wifi` 在未解密时目录可能
  存在但写入失败。所以 `safe_store()` 先 `create_dir_all`，再试写一个探针文件
  （`/data/misc/wifi/skyward/.probe`），失败就返回 `None`，静默回退到只用 B 层。
- **迁移**：启动时若 A 可写且 B 有 A 没有的条目，把它们合进 A（解锁后密码落到安全层），
  写一条 kmsg 说明迁移了几条。**B 层不删**——下一次启动可能又是未解密的。
- **权限纠正**：`lock_passwords()` 仍把早期 0666 的 B 层文件改成 0600，仍在 `Station::on()`
  里每次启动调用。

### 3.5 安全权衡（必须写明白的部分）

因为要在 **data 未解密时连网**，密码必然有一份落在 **persist（未加密分区）** 上：

- 重启还活着；
- `wipe data` / 恢复出厂也还活着；
- 拿到机器的人可以直接读出来。

A 层存在时与安卓 `WifiConfigStore` 同口径（0600 + `wifi` 属主），但它只有在 data 解锁后
才有内容。所以 B 层不是“多写了一份保险”，而是“未解密自连”这件事本身的代价。

`remember = false` 就是这个代价的逃生门：不写、且把以前写的删掉。

---

## 4. 以后 merge upstream 会冲突的文件

| 文件 | 为什么冲突 |
|------|------------|
| `crates/skyward/src/wlan.rs` | 双层存储（`SAFE` / `KEPT` / `safe_store()` / `read_passwords()` / `write_passwords()` / `forget_passwords()` / `give_to_wifi()` / `move_passwords()` / `Station::keep()`），以及 `remember_password()` 多了一个 `remember: bool` 参数。上游任何对 `saved_passwords()` / `remember_password()` 的改动都会撞上。 |
| `crates/skyward-config/src/lib.rs` | `Wlan` 新增 `auto` / `prefer` / `networks` / `remember` 四个字段，以及 `a_wlan_comes_on_by_itself_and_joins_the_networks_the_configuration_names` 测试里的断言。 |
| `crates/skyward/src/ui.rs` | `start_wlan()`（不等页面就起 WLAN）、`wlan::Command::Kept`（把页面保存的网络同步给 Worker）、`Effect::JoinWlan` 里 `remember_password(…, remember)` 的新签名，以及 `screen() == Screen::Wlan` 的门控（我们保留了它，但不再是唯一的连接路径）。 |
| `devices/odin/odin.toml` | `[wlan]` 段的 `auto = true` / `remember = true` 与注释掉的 `prefer` / `networks` 示例。 |

合并时的经验：先看 `wlan.rs` 顶部常量区（`SAFE` / `SAFE_FILE` / `KEPT` / `PASSWORDS_MODE`）
和 `saved_passwords()` 的合并顺序，再看 `ui.rs` 的 `start_wlan()` 与 `Command::Kept`——
这三处是我们与上游语义分歧最大的地方，其余多是配置字段的叠加。

---

## 5. 相关源码位置（改动后）

| 位置 | 作用 |
|------|------|
| `crates/skyward-config/src/lib.rs` `Wlan::remember` | 开关与安全权衡的 doc comment |
| `crates/skyward/src/wlan.rs` 顶部 `//!` | 两层存储与代价的说明 |
| `crates/skyward/src/wlan.rs` `saved_passwords()` | 两层合并，A 优先 |
| `crates/skyward/src/wlan.rs` `remember_password()` | 写 B，A 可写则同写 |
| `crates/skyward/src/wlan.rs` `Station::keep()` | 启动时的 `remember` 处理与迁移 |
| `crates/skyward/src/ui.rs` `Effect::JoinWlan` | 页面上加入网络时的保存入口 |
