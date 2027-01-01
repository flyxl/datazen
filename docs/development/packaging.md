# 原生版本打包与发布

当前桌面应用是 Rune 原生 Host。发布工作流位于 [release-native.yml](../../.github/workflows/release-native.yml)，按平台构建并把产物上传到 tag 对应的 draft release。

| 平台 | 产物 | 打包入口 |
| --- | --- | --- |
| Linux | `.deb` | `packaging/native/build-deb.sh` |
| macOS | `.dmg`，包含 `DataZen Native.app` | `packaging/native/build-macos-dmg.sh` |
| Windows | `.zip`，包含 `datazen-native.exe` | 工作流中的 `Compress-Archive` |

本地 Linux/macOS 打包前先构建：

```bash
cargo build --release -p datazen-rune-host
packaging/native/build-deb.sh release
# macOS:
packaging/native/build-macos-dmg.sh release
```

`vendor/rune` 必须初始化到仓库记录的固定 revision，且工作区干净。Windows 产物可在 Windows runner 或本机从 `target/release/datazen-native.exe` 压缩生成。

此发布通道目前不生成应用内更新包。发布后应在目标系统安装包中检查启动、字体、窗口、文件选择和本机数据目录访问，再发布正式 release。
