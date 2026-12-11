# G2 元数据同步参考

2026-12-10 · 当前切片实现本机发件箱、接收幂等、冲突记录和本地目录传输。

- [SQLite Session](https://www.sqlite.org/sessionintro.html) 支持变化前后的字段和冲突回调，要求兼容 schema 与声明主键，且无法记录虚表。本项目保持 SQLite 与传输格式隔离，不把 FTS 索引或整数主键带入同步包。SQLite bundled 版本和许可见 [本地备份审计](G2-local-backup.md)。
- [Zotero 固定版本](https://github.com/zotero/zotero/tree/8d0b6eaea9346da6b3cd0b55e81f18b9ce62f1bc)，核验 `chrome/content/zotero/xpcom/sync/syncLocal.js` 的冲突记录/处理路径与 `syncEngine.js` 的上传及书库版本路径，参照本地状态、远端处理和冲突的职责分离。主代码为 AGPL-3.0，ScholarFlow 独立实现数据协议。

## 远端传输

- Apache OpenDAL `v0.60.0` 于 2026-12-08 发布，固定提交 `5680570a88347660c075d9d190c880e78adab4b4` 提交于 2026-12-05。查验了 `core/README.md`、`core/Cargo.toml`、根 `LICENSE` 与 `NOTICE`。上游 Rust 最低版本 1.95，当前工程为 1.96。引入 Apache-2.0 库的最小功能集，原生 TLS 由 Reqwest 的 `native-tls` 提供。默认应用不启用远端 feature。[固定源码](https://github.com/apache/opendal/tree/5680570a88347660c075d9d190c880e78adab4b4)
- S3 的 `core/services/s3/src/backend.rs` 宣告 create-only 能力，`core.rs` 实际发送 `If-None-Match: *`，`lister.rs` 使用 ListObjectsV2。在固定提交核验了 Rust 平台 CI `.github/workflows/ci_core.yml` 和 S3 签名测试入口 `.github/workflows/test_edge_aws_oidc.yml`，本机独立执行 ScholarFlow 的循环地址模拟测试，未运行上游 AWS CI。SDK 用于请求签名、分页与条件写入，ScholarFlow 继续负责书目协议、大小限制、端点规则和错误去敏。[S3 实现](https://github.com/apache/opendal/tree/5680570a88347660c075d9d190c880e78adab4b4/core/services/s3)
- WebDAV 的 `core/services/webdav/src/docs.md` 记录部分常见实现会忽略 PUT 前提或允许并发创建成功。拒绝把 WebDAV 普通 PUT 作为不可覆盖发布。复用 `core/services/webdav/src/core.rs` 的 `MOVE Overwrite: F` 和 `lister.rs` 的 PROPFIND 解析，先验证端点移动能力。真实端点和并发条件仍需分别核验。[WebDAV 固定源码](https://github.com/apache/opendal/tree/5680570a88347660c075d9d190c880e78adab4b4/core/services/webdav)

## 同步副本

- Syncthing `v2.2.0` 于 2026-12-08 发布，固定提交 `4c7658921531133bfcb7f73679bf4263555d5332`。查验 `README.md`、MPL-2.0 `LICENSE`、`lib/config/deviceconfiguration.go` 的设备暂停字段和 `lib/model/model.go` 的连接层处理，以及 `.github/workflows/build-syncthing.yaml` 的 macOS、Windows 和 Linux Go 测试矩阵。参照按设备管理本机暂停状态的行为，未在本机编译上游，无代码复制或依赖引入。[固定源码](https://github.com/syncthing/syncthing/tree/4c7658921531133bfcb7f73679bf4263555d5332)

## 凭据与远端配置的匹配

- Git `v2.52.0` 固定提交 `9a2fb147f2c61d0cab52c883e7e26f5b7948e3ed`（2025-11-17）。核对 `credential.c` 的匹配和路径规则、`Documentation/gitcredentials.adoc`、`t/t0300-credentials.sh` 和 GPL-2.0 `COPYING`。参考按远端上下文查找凭据的做法，ScholarFlow 匹配完整配置（含路径和账号），并按本机副本隔离。只核对源码和现有测试入口，未复制代码、引入依赖或运行上游测试。[固定源码](https://github.com/git/git/tree/9a2fb147f2c61d0cab52c883e7e26f5b7948e3ed)
