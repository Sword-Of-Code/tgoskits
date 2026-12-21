# StarryOS 构建与启动速查

命令默认在仓库根 `~/tgoskits` 执行。`cargo xtask` 与 `./target/debug/tg-xtask` 等价。

## 0. 速查表

| 场景 | 命令 |
| --- | --- |
| 列出板卡/预设 | `cargo xtask starry config ls` |
| 选配置 | `cargo xtask starry defconfig rock-4d` |
| 看生效配置 | `cargo xtask starry config show` |
| 只编内核 | `cargo xtask starry build` |
| 下载 rootfs | `cargo xtask starry rootfs --arch aarch64` |
| QEMU 启动 | `cargo xtask starry qemu` |
| U-Boot 串口上板 | `cargo xtask starry uboot` |
| 远程板卡服务 | `cargo xtask starry board -b <板型> --server <IP> --port <端口>` |
| 跑 app | `cargo xtask starry app qemu -t <case>` / `app board -t <case>` |
| 跑测试 | `cargo xtask starry test qemu --arch aarch64 -c <case>` / `test board -c <case>` |
| 编内核模块 | `cargo xtask starry kmod build` |
| 查子命令参数 | `cargo xtask starry <子命令> --help` |

## 1. 仓库与目录

| 路径 | 内容 |
| --- | --- |
| `os/StarryOS/` | StarryOS 内核（`starryos/src/main.rs` 入口，`kernel/src/entry.rs` 建 PID 1） |
| `os/StarryOS/configs/board/` | 板卡运行配置：`<板>-uboot.toml`、`<板>-board.toml`、`<板>.dtb` |
| `os/StarryOS/configs/qemu/` | QEMU 运行配置 |
| `scripts/axbuild/src/starry/config/presets/*.rs` | 构建预设（features、log、CPU 数），如 `rock_4d.rs` |
| `scripts/axbuild/src/context/resolve.rs` | 配置合并优先级的实现 |
| `tmp/axbuild/.starry.toml` | 配置快照，后续命令沿用 |
| `tmp/axbuild/config/starryos/build-<target>.toml` | 生成的构建配置（≈ Linux `.config`） |
| `target/<target>/release/starryos{,.bin}` | 内核 ELF / 裸二进制 |
| `target/axbuild/rootfs/rootfs-<arch>-alpine.img` | rootfs 镜像（单分区 ext4） |
| `apps/starry/<case>/` | 可运行应用场景 |
| `test-suit/starryos/` | CI 回归用例，说明见 `test-suit/starryos/GUIDE.md` |

## 2. 内核配置

### 2.1 步骤

1. `cargo xtask starry config ls`：列出可选板卡名。
2. `cargo xtask starry defconfig rock-4d`：用预设生成构建 TOML，并写入快照。
3. `cat tmp/axbuild/config/starryos/build-aarch64-unknown-none-softfloat.toml`：查看或手工修改。
4. `cargo xtask starry config show`：只看最终生效配置，不构建、不改快照。

### 2.2 配置优先级（高 → 低）

1. 命令行 `--smp` / `--target` / `--arch` / `--config` / `--preset`。
2. `--config` 指定的 TOML 或 `--preset` 指定的预设。
3. 快照 `tmp/axbuild/.starry.toml`（只在命令行没给 `--preset/--config/--arch/--target` 时继承）。
4. 预设源码 `scripts/axbuild/src/starry/config/presets/<板>.rs` 的默认值。

补充：`target` 按"命令行 > TOML 的 `target` > 快照"取；`--smp` 覆盖 `max_cpu_num`；`--qemu-config` / `--uboot-config` 同样是命令行优先于快照。

### 2.3 构建 TOML 字段

| 字段 | 含义 | Linux 对应 |
| --- | --- | --- |
| `target` | 目标三元组，决定架构 | `ARCH=` |
| `features` | 启用的驱动和子系统 | `CONFIG_*` |
| `log` | 日志级别（`Warn`、`Info`…） | `loglevel=` |
| `max_cpu_num` | 最大 CPU 数 | `CONFIG_NR_CPUS` |
| `fit_its` | uImage 打包模板 | `make uImage` |

架构与三元组：`aarch64`→`aarch64-unknown-none-softfloat`，`riscv64`→`riscv64gc-unknown-none-elf`，`x86_64`→`x86_64-unknown-none`，`loongarch64`→`loongarch64-unknown-none-softfloat`。

例 1：Rock 4D 生成的配置

```toml
target = "aarch64-unknown-none-softfloat"
features = ["ax-driver/realtek-rtl8125", "ax-driver/rockchip-soc",
            "ax-driver/rockchip-dwc-xhci", "ax-driver/rockchip-sdhci",
            "ax-driver/rockchip-dwmmc", "rknpu"]
log = "Info"
max_cpu_num = 8
```

例 2：临时改 CPU 数、换自己的配置

```bash
cargo xtask starry build --smp 4                       # 只改 CPU 数，其余沿用快照
cargo xtask starry build --config my-build.toml        # 用自己的 TOML，不继承快照
```

## 3. 编译内核

1. `cargo xtask starry defconfig <板>`：选配置。
2. `cargo xtask starry build`：TOML → cargo 参数 → `cargo build --package starryos` → `rust-objcopy` 生成 `.bin`。
3. `ls target/aarch64-unknown-none-softfloat/release/`：查看产物 `starryos`（ELF）和 `starryos.bin`。

例 1：`cargo xtask starry build --arch riscv64`，换架构编译。
例 2：`cargo xtask starry build --debug`，生成 debug 版本。

## 4. QEMU 运行

1. `cargo xtask starry defconfig qemu-aarch64`：选 QEMU 预设。
2. `cargo xtask starry qemu`：编译，缺 rootfs 时自动下载，然后启动。
3. 串口出现 `root@starry:` 即启动成功。

| 参数 | 作用 |
| --- | --- |
| `--rootfs <IMAGE>` | 指定 rootfs 镜像，跳过自动下载 |
| `--rootfs-write-policy discard` | 默认值：guest 写入进临时快照，退出即丢 |
| `--rootfs-write-policy persist` | guest 写入回写镜像（不能和驱动选项 `snapshot=` 同用） |
| `--qemu-config <toml>` | 指定 QEMU 参数和成功/失败匹配规则 |
| `--debug` | 按 debug profile 编译（TOML 设了 `profile` 则以 TOML 为准），QEMU 加 `-s -S`：GDB 端口 1234，CPU 停在第一条指令 |

例 1：`cargo xtask starry qemu --rootfs target/axbuild/rootfs/my.img --rootfs-write-policy persist`，用放了 app 的镜像启动，guest 里的改动保留。
例 2：`cargo xtask starry qemu --debug`，另开终端：`gdb-multiarch target/aarch64-unknown-none-softfloat/debug/starryos -ex 'target remote :1234'`，再 `c` 继续运行。

## 5. 板端 U-Boot 运行（Rock 4D）

### 5.1 步骤

1. `cargo xtask starry defconfig rock-4d`: 生成 TOML 内核配置，且记录在快照 .starry.toml 中。
2、`cargo xtask starry uboot --uboot-config os/StarryOS/configs/board/rock-4d-uboot.toml`: 在 .starry.toml 快照中增加 uboot config 配置信息。
2. 串口接 USB 转串口，确认 `/dev/ttyUSB0`、波特率 1500000。
3. `cargo xtask starry uboot`：编译 → 打 FIT（内核 + `rock-4d.dtb`）→ 串口 `loady`（或 TFTP）→ `bootm`。

### 5.2 `rock-4d-uboot.toml`

```toml
serial = "/dev/ttyUSB0"          # 串口，写在配置里，可改
baud_rate = "1500000"
dtb_file = "os/StarryOS/configs/board/rock-4d.dtb"   # 仓库自带，随 RK3576 支持一起提交
fail_regex = ["panicked at"]
# 可选：kernel_load_addr / fit_load_addr / bootm_addr 固定地址
```

### 5.3 加载地址怎么定（ostool `src/run/uboot.rs`）

| 对象 | 取值顺序 |
| --- | --- |
| 内核入口 | `kernel_load_addr` → `$kernel_addr_r` → `$loadaddr` → 报错 |
| FIT 传输地址 | `fit_load_addr` → `$kernel_comp_addr_r` → `$kernel_addr_c` → 内核入口 + 32 MB 后按 16 MB 对齐 |
| DTB | `$fdt_addr_r` |

在 U-Boot 命令行查看实际值：

```
printenv kernel_addr_r kernel_comp_addr_r kernel_addr_c fdt_addr_r loadaddr
```

### 5.4 U-Boot 命令行常用查询

```
mmc list              # 列出 MMC 设备，确认 SD 卡编号
mmc dev 1             # 切到 SD 卡
mmc part              # 打印分区表
fstype mmc 1:2        # 第 2 分区的文件系统类型
ls mmc 1:1 /          # 列出 BOOT 分区文件
fatload mmc 1:1 0x60200000 starryos.bin   # 从分区 1 读文件到内存 0x60200000
```

例：SD 卡离线启动时 `boot.cmd` 的核心就是 `mmc dev 1 && fatload mmc 1:1 0x60200000 starryos.bin`，再跳转执行。

## 6. SD 卡

### 6.1 当前卡的布局（3.75 GB，MBR，512 B 扇区）

| 扇区 | 内容 | 谁读 |
| --- | --- | --- |
| 0 | MBR 分区表 | BootROM / U-Boot / 内核 |
| 1–32767（16 MB） | 分区外保留区：按 Rockchip 惯例 64 起放 idbloader，16384 起放 `u-boot.itb`（U-Boot 也可能在 SPI Flash） | BootROM |
| 32768–155647 | 分区 1：FAT，卷标 `BOOT`，60 MB；`starryos.bin`、`starry.itb`、`boot.cmd`、`boot-direct.cmd`、`entry.bin` | U-Boot |
| 155648 起 | 分区 2：ext4，3.68 GiB（7,708,672 扇区） | 内核挂为 `/` |

要点：U-Boot 只把分区 1 的文件读进 RAM，不传 rootfs；内核起来后按 `root=` 挂载分区 2。

### 6.2 读卡器接入 WSL

```powershell
# Windows 管理员 PowerShell
winget install usbipd                 # 只装一次
usbipd list                           # 找 VID 05e3:0749（Genesys 读卡器）的 BUSID
usbipd bind --busid 2-3               # 只做一次
usbipd attach --wsl --busid 2-3       # 接入 WSL
usbipd detach --busid 2-3             # 用完释放，再拔卡
```

```powershell
# 不接入 WSL，只在 Windows 侧只读查看
Get-Disk                               # 卡的大小和分区表类型
Get-Partition -DiskNumber 1            # 各分区起止
Get-ChildItem F:\                      # BOOT 分区文件
```

### 6.3 WSL 里查看分区（把 `sdX` 换成实际设备，别选成 WSL 系统盘）

```bash
lsblk -f                    # 分区、文件系统、LABEL、UUID
sudo fdisk -l /dev/sdX      # 分区表类型和起止扇区
sudo blkid                  # UUID / PARTUUID，可用于 root=
sudo dd if=/dev/sdX bs=512 skip=64 count=4 2>/dev/null | xxd | head      # 32 KB 处是否有 idbloader
sudo dd if=/dev/sdX bs=512 skip=16384 count=4 2>/dev/null | xxd | head   # 8 MB 处是否有 u-boot.itb
```

### 6.4 内核怎么选根分区

- 有 `root=` 时严格按它选：`/dev/mmcblk0p2`、`PARTUUID=…`、`PARTLABEL=…`、文件系统 UUID。
- 没有 `root=` 时按默认规则从候选块设备里选（`fs/ax-fs-ng/src/root/mod.rs` 的 `select_default_root`）。

## 7. rootfs 镜像

### 7.1 查看镜像

```bash
cd target/axbuild/rootfs
file rootfs-aarch64-alpine.img          # 显示 ext4 → 单分区镜像
fdisk -l rootfs-aarch64-alpine.img      # 不列分区 → 确认没有分区表
dumpe2fs -h rootfs-aarch64-alpine.img   # Block count / Free blocks 算实际用量
resize2fs -P rootfs-aarch64-alpine.img  # 估算最小可缩大小
```

当前镜像：容量 3.99 GiB，实际已用约 2.14 GiB；`resize2fs -P` 估算最小约 3.98 GiB，缩到 3600M 被拒。所以它**不能 dd 到 3.68 GiB 的分区 2**。

### 7.2 大小相关命令

| 命令 | 看什么 |
| --- | --- |
| `ls -lh x.img` | 文件标称大小（箱子大小） |
| `du -sh x.img` | 文件在硬盘上实际占用；`-s` 汇总，`-h` 人类可读单位 |
| `df -h /mnt/img` | 已挂载文件系统的总量、已用、可用 |
| `sudo du -sh /mnt/img` | 镜像里文件总量，就是 `cp -a` 要复制的量 |

### 7.3 挂载

```bash
sudo mkdir -p /mnt/img                                    # 挂载点必须是已存在的目录
sudo mount -o loop,ro rootfs-aarch64-alpine.img /mnt/img  # loop：把文件当磁盘；ro：只读
findmnt /mnt/img                                          # 看挂了哪个设备
sudo umount /mnt/img                                      # 报 busy 就先 cd ~ 再卸载
```

挂载后 `/mnt/img` 就是镜像的 `/`，`/mnt/img/usr/bin` 对应镜像内 `/usr/bin`。

## 8. 把 app 放进 rootfs

`cargo xtask starry rootfs` 只下载镜像，不放 app。app 是普通 Linux 用户态程序（AArch64 ELF，推荐 musl 静态链接），不编进内核。

### 8.1 编译 app

```bash
aarch64-linux-musl-gcc -static -O2 hello.c -o myapp                   # C
cargo build --release --target aarch64-unknown-linux-musl             # Rust（target 已装）
file myapp                                                            # 确认 ARM aarch64, statically linked
```

### 8.2 方式一：放进镜像副本，给 QEMU 用（A、B 二选一）

```bash
cd target/axbuild/rootfs
cp --sparse=always rootfs-aarch64-alpine.img my.img       # 只改副本
```

A：挂载后复制（需 sudo）

```bash
sudo mount -o loop my.img /mnt/img
sudo cp myapp /mnt/img/usr/bin/ && sudo chmod 755 /mnt/img/usr/bin/myapp
sudo umount /mnt/img                                      # 不卸载数据可能没写回
```

B：debugfs（免 sudo、免挂载，xtask 内部用法）

```bash
chmod 755 myapp
debugfs -w -R "write myapp /usr/bin/myapp" my.img         # -w 可写，-R 执行一条命令后退出
debugfs -w -R "rm /usr/bin/myapp" my.img                  # 更新前先删，write 不覆盖
```

然后：`cargo xtask starry qemu --rootfs target/axbuild/rootfs/my.img`。

### 8.3 方式二：写进 SD 卡分区 2，给板子用（不用 dd）

```bash
sudo mkdir -p /mnt/img /mnt/sd
sudo mount -o loop,ro rootfs-aarch64-alpine.img /mnt/img  # 原镜像只读，作复制来源
sudo mkfs.ext4 -L rootfs /dev/sdX2                        # 清空并格式化分区 2
sudo mount /dev/sdX2 /mnt/sd
sudo cp -a /mnt/img/. /mnt/sd/                            # 只复制约 2.1 GiB 文件，-a 保留权限和链接
sudo cp myapp /mnt/sd/usr/bin/ && sudo chmod 755 /mnt/sd/usr/bin/myapp
df -h /mnt/sd                                             # 确认已用约 2.1G
sync && sudo umount /mnt/sd /mnt/img
```

只更新 app 时，挂载 `/dev/sdX2` 后直接 `cp` 即可。

### 8.4 方式三：板子 shell 里通过网络拉取

```sh
ip link                                     # 先确认除 lo 外有网卡
wget -O /usr/bin/myapp http://<宿主机IP>:8000/myapp && chmod 755 /usr/bin/myapp && sync
```

宿主机侧：`python3 -m http.server 8000`。注意：Rock 4D 预设只开了 PCIe 网卡 `realtek-rtl8125`，板载 `rk3576-gmac` 在 `drivers/` 中未找到驱动，板载网口大概率不可用。

## 9. app 场景与测试用例

### 9.1 `apps/starry/<case>/`

| 文件 | 作用 |
| --- | --- |
| `build-<target>.toml` | 内核构建配置 |
| `qemu-<arch>.toml` | QEMU 参数和验收规则 |
| `board-<board>.toml` | 板卡运行配置 |
| `prebuild.sh` | 构建前往 rootfs overlay 注入文件 |
| `init.sh` | 启动后发给 shell 的首条命令 |

```bash
cargo xtask starry app list                         # 列出 app
cargo xtask starry app qemu -t top                  # 例：QEMU 跑 apps/starry/top
cargo xtask starry app board -t <case> -b <板型> --server <IP> --port <端口>
```

例：`apps/starry/top` 用 `prebuild.sh` 执行 `install -Dm0755 top-test.sh $OVERLAY/usr/bin/`，QEMU 启动后等 `root@starry:`，执行脚本，匹配 `TOP_TEST_PASSED`。

### 9.2 `test-suit/starryos/`

| 命令 | 行为 |
| --- | --- |
| `cargo xtask starry test qemu --arch aarch64 -l` | 列出 QEMU 用例 |
| `cargo xtask starry test qemu --arch aarch64 -c <case>` | `-c` 只跑一个用例：编译用例的 `c/` 目录，用 debugfs 注入镜像，启动 QEMU 并判定 |
| `cargo xtask starry test qemu -c <case> --rootfs my.img` | 用指定镜像跑 |
| `cargo xtask starry test board -l` | 列出板测用例 |
| `cargo xtask starry test board --board rock-4d` | 跑某板全部用例：产物上传 ostool-server，板子用 `wget ${sessionFile:...}` 下到 `/tmp`，需要网络和板卡服务器 |

`qemu-*.toml` 关键字段：`args`（透传 QEMU，`${workspace}` 替换为仓库根）、`to_bin`、`timeout`、`fail_regex`、`[[shell_check_steps]]`（等提示符、发命令、正则判定）。

## 10. 排障入口

| 问题 | 去哪看 |
| --- | --- |
| 配置到底用了哪个 | `cargo xtask starry config show`、`cat tmp/axbuild/.starry.toml` |
| 某参数含义 | `cargo xtask starry <子命令> --help` |
| 日志太少 | 构建 TOML 设 `log = "Info"` 或 `"Debug"` |
| U-Boot 地址/传输 | `~/.cargo/registry/src/*/ostool-0.32.0/src/run/uboot.rs` |
| 根分区选择 | `fs/ax-fs-ng/src/root/mod.rs` |
| init 启动顺序 | `os/StarryOS/starryos/src/main.rs`（`/sbin/init`→`/etc/init`→`/bin/init`→`/bin/sh`） |
| 构建流程 | `scripts/axbuild/src/starry/build.rs` |
