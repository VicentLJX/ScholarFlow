# ScholarFlow 账号与云同步接口 v1

服务器实现此接口后，桌面端的 `AccountClient` 与 `AccountTransport`（`src-tauri/src/metadata_transport/account.rs`，feature `account-sync`）即可直接使用，同步引擎无需修改。表结构见 [`server/mysql/001_init.sql`](../../server/mysql/001_init.sql)，设计理由见 [ADR 0013](../adr/0013-account-sync-interface.md)。

## 通用约定

- 基础地址形如 `https://sync.example.com`，接口在 `/api/v1` 下。必须用 HTTPS；客户端只对 `127.0.0.1`/`localhost` 放行 HTTP（本机测试用）。
- 请求与响应正文为 UTF-8 JSON（同步包和 PDF 为二进制）。时间为 UTC 毫秒整数。
- 除状态检查、注册、登录、刷新外，请求都带 `Authorization: Bearer <accessToken>`。
- 出错时返回合适的 HTTP 状态码和正文 `{"error": {"code": "...", "message": "给用户看的中文说明"}}`。客户端依赖的 `code`：

| HTTP | code | 含义 | 客户端行为 |
| --- | --- | --- | --- |
| 400 | `invalid_request` | 参数或格式错误 | 显示 message |
| 401 | `token_expired` | 访问令牌过期 | 用刷新令牌换新令牌后重试一次 |
| 401 | `unauthorized` | 令牌无效、会话已撤销、刷新令牌被重放 | 清除本机令牌，要求重新登录 |
| 403 | `device_revoked` | 本设备已被撤销 | 清除令牌，提示用户 |
| 403 | `forbidden` | 无权访问该文献库，或设备写入了不属于自己的对象名 | 显示 message |
| 404 | `not_found` | 对象或附件不存在 | 按缺失处理 |
| 409 | `email_taken` | 注册邮箱已存在 | 显示 message |
| 412 | `already_exists` | 对象名已存在（不可覆盖写入） | 视为「已存在」，不报错 |
| 413 | `too_large` | 超过大小限制或配额 | 显示 message |
| 422 | `hash_mismatch` | 上传内容与声明的 SHA-256 或大小不符 | 显示 message |
| 429 | `rate_limited` | 请求过多 | 稍后重试 |

## 服务状态

`GET /api/v1/status` 返回 `200` 和以下 JSON：

```json
{"service":"scholarflow-sync","apiVersion":1}
```

该接口无需身份验证，仅用于桌面端「设置 → 自建同步服务 → 测试连接」。客户端使用 5 秒超时，读取至多 4 KiB，不跟随重定向。该请求无需访问账号、文献库或附件。服务器响应不包含数据库或存储详情。缺少此路由的服务无法通过设置页的状态检查。

## 账号

### `POST /api/v1/auth/register`

```json
{ "email": "a@example.com", "password": "至少 10 个字符", "displayName": "张三" }
```

→ `201 {"user": User}`。服务器用 Argon2id 哈希密码，邮箱去首尾空白并转小写；可选择发送验证邮件（`auth_tokens`）。

### `POST /api/v1/auth/login`

```json
{
  "email": "a@example.com",
  "password": "…",
  "device": { "id": "<本机副本 UUID>", "name": "Vincent 的 MacBook", "platform": "macos", "appVersion": "0.1.0" }
}
```

→ `200 Session`。`device.id` 为桌面端同步副本 ID（同步包对象名中的设备段）。同一账号下首次出现时新建 `devices` 行；该设备已撤销则返回 `403 device_revoked`。

```json
{
  "accessToken": "…", "accessExpiresAt": 1765400000000,
  "refreshToken": "…", "refreshExpiresAt": 1770500000000,
  "user": { "id": "<uuid>", "email": "a@example.com", "displayName": "张三" },
  "device": { "id": "<uuid>", "name": "…", "platform": "macos", "createdAt": 0, "lastSeenAt": 0, "revokedAt": null, "current": true }
}
```

令牌为至少 32 字节的随机值（Base64url），数据库只存 SHA-256。建议访问令牌 15 分钟、刷新令牌 60 天。

### `POST /api/v1/auth/refresh`

`{"refreshToken": "…"}` → `200 Session`（新的一对令牌）。旧刷新令牌哈希移入 `previous_refresh_hash`。若收到的是 `previous_refresh_hash`（已轮换掉的令牌），说明令牌被复制：撤销整个会话，返回 `401 unauthorized`，记 `audit_events`。

### `POST /api/v1/auth/logout`

撤销当前会话 → `204`。

### `GET /api/v1/me`

→ `200 {"user": User, "storageUsedBytes": 0, "storageQuotaBytes": 5368709120}`

## 设备

- `GET /api/v1/devices` → `200 {"devices": [Device…]}`，`current` 标出发请求的设备。
- `DELETE /api/v1/devices/{deviceId}` → `204`。设置 `revoked_at`，撤销该设备全部会话；之后该设备的任何请求返回 `403 device_revoked`。撤销不删除它已上传的同步包，其他设备照常接收。

## 文献库

- `GET /api/v1/libraries` → `200 {"libraries": [{"id": "<library uuid>", "name": "…", "role": "owner", "createdAt": 0}]}`
- `PUT /api/v1/libraries/{libraryId}` `{"name": "我的文献库"}` → 首次 `201`，已存在且归属本账号 `200`（幂等）。`libraryId` 为桌面文献库 UUID。属于其他账号则 `403 forbidden`。

以下对象与附件接口都要求当前用户是该库成员（v1 只有 owner）。

## 同步对象（同步包）

对象名只允许 `metadata-` 开头、小写字母数字与 `-` `.`、最长 160 字节，且库段必须等于路径中的 `libraryId`。

### `GET /api/v1/libraries/{libraryId}/objects?prefix=&after=&limit=`

→ `200 {"objects": [{"key": "…", "seq": 17, "size": 1234}], "next": 17}`

- 按 `seq`（`sync_objects.id`）升序；`after` 只返回更大的 seq；`limit` 默认且最多 1000。
- `next` 为本页最后一个 seq，没有更多时为 `null`。客户端循环直到 `next` 为 `null`。

### `GET /api/v1/libraries/{libraryId}/objects/{key}`

→ `200`，`Content-Type: application/json`，正文为上传时的原始字节。

### `PUT /api/v1/libraries/{libraryId}/objects/{key}`

请求头 `If-None-Match: *`，正文为同步包字节（≤ 32 MiB）。

- 新建 → `201`；同名已存在 → `412 already_exists`（绝不覆盖，由 `UNIQUE (library_id, object_key)` 保证）。
- 服务器必须检查对象名中的设备段等于当前会话设备的 `device_uuid`，否则 `403 forbidden`，防止一台设备冒充另一台发布。

## 附件（PDF）

### `PUT /api/v1/libraries/{libraryId}/blobs/{sha256}`

`sha256` 为 64 位小写十六进制。请求头 `Content-Length` 必填（≤ 100 MiB），正文为 PDF 字节。

- 服务器边接收边算 SHA-256，写到临时文件；哈希或长度不符 → `422 hash_mismatch` 并删除临时文件。
- 校验通过：若 `blobs` 中已有该哈希，复用物理文件；否则移动到 `storage_key`。然后插入 `library_blobs`、增加用户 `storage_used_bytes`（超配额 → `413 too_large`），在一个事务里完成。
- 该库已有此哈希 → `200`（仍需完整上传；服务器不能因为别的账号有同一文件就免传，否则会泄露文件是否存在）；新增 → `201`。

### `GET /api/v1/libraries/{libraryId}/blobs/{sha256}`

→ `200`，`Content-Type: application/pdf`，`Content-Length` 为文件大小。仅当 `library_blobs` 有该库的记录时可读，否则 `404`。

## 与桌面端同步协议的对应

| 桌面端 `MetadataTransport` | 接口 |
| --- | --- |
| `list(prefix)` | `GET …/objects?prefix=`（自动翻页） |
| `read(key)` | `GET …/objects/{key}` |
| `create(key, data)` | `PUT …/objects/{key}`，`201` → true，`412` → false |
| `create_blob("attachment-<库>-<sha>.pdf")` | `PUT …/blobs/{sha}`，`201` → true，`200` → false |
| `read_blob(key)` | `GET …/blobs/{sha}` |

## 服务器上线前检查清单

0. 在桌面端测试服务地址，确认无认证的状态接口返回 ScholarFlow 同步协议 v1。
1. 在空库执行 `server/mysql/001_init.sql`，`SHOW CREATE TABLE` 确认 11 张表、外键与 CHECK 均已建立；`max_allowed_packet` ≥ 64M。
2. 同一 `(library_id, object_key)` 插入两次，第二次必须因唯一键失败。
3. 删除一个测试用户，确认其设备、会话、文献库、同步包、库附件记录随之删除，物理文件留给清理任务。
4. 用桌面端 `cargo test --features account-sync --test account_sync` 中的场景对照真实服务器（换成真实地址与测试账号）。
