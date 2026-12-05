# oss-rs

对象存储服务：文件上传 / 下载 / 预览（支持 Range）、存储桶与引用管理、按内容去重（秒传）。

服务本体**不做令牌验签、不做权限点** —— 鉴权交给网关，oss 只负责「身份透传 + 存文件」。

基于 [robotech-rs](../robotech-rs) 框架（axum + sea-orm），与 syn / dtw / jobx 等仓同一套分层宏：
`mo` → `dto` → `vo` → `dao` → `svc` → `ctrl` → `router`。

## 仓库结构

| 目录 | 内容 |
|---|---|
| `oss-api` | 契约层：`mo`（实体）/ `dto` / `vo`。服务端与客户端共用，加字段只改这里 |
| `oss-api-client` | 调用方用的 HTTP 客户端（CRUD 由 `#[feign]` 生成，文件接口手写） |
| `oss-svr` | 服务本体：`dao` / `svc` / `web`（ctrl、router、api_doc）/ `wkr` / `config` |
| `oss-web` | 前端控制台：React + Vite + Tailwind，桶管理、文件台与上传进度；同时作为 uiam 联邦模块 `oss-web/oss-app` |
| `model/` | PowerDesigner 模型（`.pdm` / `.ldm`）与导出的建表脚本 —— **库结构的唯一事实来源** |
| `doc/` | 建模指南、升级数据库、手工测试文件上传 |

## 快速开始

前置：PostgreSQL。迁移在启动时由 `db_migrate!` 自动执行，不需要手工建表。

```bash
# 本地开发：免登录，操作人固定 user_id = 0
APP_PROFILE=dev cargo run

# 生产：要求 X-User-Id（由网关注入），缺了就是 401
APP_PROFILE=prod cargo run
```

- 配置文件默认取**与二进制同名**的 `oss-svr.toml`，可用 `-c <path>` 指定。
- 命令行：`-c/--config-file`、`-p/--port`、`-s/--signal`（`start` 默认 / `restart` / `stop` / `kill`）。
- 健康检查 `GET /actuator/health`（默认暴露，供 Consul 探活）；API 文档 `GET /swagger-ui/`。

### 环境变量

配置源的环境变量前缀是 `APP`，但**只有顶层键**能被覆盖（如 `APP_PROFILE`）。
`[db]`、`[web]` 这类嵌套段只能改配置文件或走配置中心 —— 框架没设层级分隔符，
嵌套键要求环境变量名里带 `.`，shell 里写不出来。

## 前端 oss-web

`oss-web/` 是独立 Vite 工程，依赖本机 Node.js / pnpm。开发期直连本地 oss-svr：

```bash
cd oss-web
pnpm install
pnpm dev            # http://localhost:5179，/oss-svr 反代到 127.0.0.1:9840 并剥掉前缀
pnpm typecheck
pnpm build          # PUBLIC_BASE=/oss-web/，产物在 dist/
```

- 独立站用 `VITE_AUTH_MODE=disabled`（`.env.development`），请求固定带 `X-User-Id: 0`，与 `APP_PROFILE=dev` 的 oss-svr 对齐。
- 生产构建走网关前缀 `VITE_API_BASE=/oss-svr`、`VITE_AUTH_MODE=required`，身份由adm的 HttpOnly Cookie 经网关注入。
- 联邦模式暴露 `oss-web/oss-app`，uiam 桌面已登记 `oss` 应用；开发联调设 `VITE_OSS_REMOTE_ENTRY=http://localhost:5179/remoteEntry.js`。
- 部署时需在网关静态路由加入 `/oss-web`（`spa = true`），`deploy-all.sh --with-web` 会把 `dist/` 发布到同名静态目录。
- 上传进度走 XHR（fetch 无上传进度事件）；multipart 的 `file` 字段必须最后发送，前端只传 `fileName` + `file`，hash 由服务端按实际字节计算。

## 鉴权与部署位置

oss 假设自己跑在 gatex 网关后面，只认一个头 `X-User-Id`：

| 场景 | 行为 |
|---|---|
| `APP_PROFILE=dev` | 免登录，操作人固定 `0`，并**覆盖**请求里自带的 `X-User-Id`（否则本地调试还能伪造，免登录就成了越权） |
| 其它（缺省即 `prod`） | 缺 `X-User-Id` 或值非法 → 401 |
| `/oss/file/download/*`、`/oss/file/preview/*` | **匿名放行**。这两个 URL 由 `<img src>` / `<a download>` / iframe 直接打开，浏览器不会带自定义头 |

放行名单写在 `oss-svr/src/web/auth.rs` 的 `CONTENT_PATH_PREFIXES`，有单测守着
（`router_gates_business_routes_but_not_content_urls` 用 `tower::oneshot` 打真实请求，
同时验证「中间件挂上了」与「名单生效」）。

`profile` 只接受 `dev` / `test` / `prod`，拼错会让进程**启动失败**，而不是悄悄退回某个分支。
也**不要**把 `profile = "dev"` 写进 `oss-svr.toml`：那等于所有镜像默认免登录，
生产漏配一次就是一个没有门槛的存储服务。

## API

三组 CRUD（由 `#[router(crud)]` 生成，路径前缀来自路由结构体名）+ 三个文件接口：

| 方法 | 路径 | 说明 |
|---|---|---|
| POST / PUT | `/oss/bucket` | 新建 / 修改存储桶 |
| DELETE | `/oss/bucket/{id}` | 删除存储桶 |
| DELETE | `/oss/bucket/cascade/{id}` | 级联删除（连同桶内引用） |
| GET | `/oss/bucket/{id}`、`/list`、`/page`、`/count`、`/ex/{id}` | 查询 |
| — | `/oss/obj`、`/oss/obj-ref` | 同上（物理对象 / 引用） |
| POST | `/oss/file/upload/{bucket}` | 上传（multipart） |
| GET | `/oss/file/download/{obj_id}` | 下载（`attachment`） |
| GET | `/oss/file/preview/{obj_id}` | 预览（`inline`，支持 Range） |

`{obj_id}` 形如 `1234567890123456789.jpg`：数字是**引用 id**，后缀可省略
（非预览类型的下载地址本来就不带后缀）。完整清单以 Swagger 为准。

## 上传协议

`POST /oss/file/upload/{bucket}`，`multipart/form-data`：

| 字段 | 必填 | 说明 |
|---|---|---|
| `fileName` | 否\* | 用户可见的文件名，决定扩展名与能否预览 |
| `hash` | 否 | 内容 SHA-256（小写 hex）。给了就校验，不符则拒收并删掉已写入的文件 |
| `size` | 否 | 字节数。给了就校验 |
| `file` | 见下 | 文件内容，**必须放在最后一个字段** |

\* 不传 `fileName` 时退回 part 自带的文件名；两者都没有则报「上传文件没有文件名」。

### 秒传

不带 `file`、只带 `fileName` + `hash` + `size`：服务端按 `(size, hash)` 查已有对象，
命中就直接建一条新引用并返回「上传成功（秒传）」，**一个字节都不收**；
没命中则报错，调用方要退回带 `file` 的真实上传。客户端对应 `OssFileApiClient::upload_instant`。

> 秒传信任客户端声明的 `hash` / `size`。这与 S3 的 `CompleteMultipartUpload` 是同一个取舍：
> 服务端没有独立算出指纹的办法，除非把整个文件再传一遍，那样秒传本身就不存在了。
>
> 带 `file` 的路径相反：**一律以服务端实际收到的字节为准**，不会「看到声明的 hash 命中就提前
> 返回、根本不读 body」。想省带宽走秒传，想省磁盘本来也省不了 —— 内容反正已经发过来了。

## 存储与一致性

落盘路径：`<APP_DIR>/<file-root-dir>/<bucket>/<file-dir-format>/<obj_id>`。
默认 `storage/` + `%Y/%m/%d/%H`；本仓 `oss-svr.toml` 配的是 `%Y/%m/%d`。

### 上传的事务边界

文件系统与数据库没有共同事务，所以**文件 I/O 不在任何数据库事务里**：

1. 短事务：插 `oss_obj` 占位行（`completed = false`，`hash` / `size` 仍为 NULL）
2. 无事务：把字节流写进最终路径，边写边算 SHA-256 与大小
3. 短事务：命中已有对象 → 删掉自己这份、引用指向对方、删占位行；
   否则补 `hash` / `size`、置 `completed = true`、建 `oss_obj_ref`

占位行的 `hash` 是 NULL，所以既不会被去重查询命中（那是按 hash + size 查的），
也不会撞 `(size, hash)` 唯一约束（Postgres 的唯一索引不约束 NULL）。

任何一步失败留下的都是「`completed = false` 且没有引用」的行，孤儿清理认得它。
反过来「先写文件、后建行」一旦崩溃，留下的是**没有任何行指向的文件** —— 那种垃圾没人能发现。

### 孤儿清理

`oss_obj` 会积下没人引用的行（并发上传同一份内容时，后完成的那一方会把引用指向对方，
自己那行就再没人引用）。`wkr/orphan_wkr.rs` 把它注册成 jobx 计划任务，默认每小时清一页（500 条）。

- 依赖 `[redis]`（执行器收任务）与 `[api.jobx]`（注册计划）；**缺任一项只 warn 跳过**，
  上传下载不受影响。
- `min-age-duration`（默认 10 分钟）是**安全阀**：只清「创建超过这个时长」的行，
  避免在「占位行已提交、文件还在写」的窗口里删掉正在上传的文件。**别改成 0。**
- 参数在 `[oss-clean-job]`，默认就注册，不写这一段也按默认值跑。
- 单条失败不终止整轮：删不掉的留到下一轮，不会丢。

## 数据模型

| 表 | 作用 | 关键约束 |
|---|---|---|
| `oss_bucket` | 存储桶，可禁用 | `ak_name_oss_bucket` |
| `oss_obj` | 物理对象，一条记录 = 磁盘上一份文件 | `ak_path_oss_obj`；`ak_size_and_hash_oss_obj`（去重靠它）；`idx_oss_obj_create_ms`（孤儿清理走这条索引） |
| `oss_obj_ref` | 引用，用户看到的「文件」 | `ak_download_url_oss_obj_ref`；`obj_id` 外键指向 `oss_obj` |

一份内容（`oss_obj`）可以被多条引用共用：删引用不动文件，删对象才删文件。

## 改库结构

**从模型改起**，不要直接写迁移：

1. 改 `model/oss-pgsql.pdm` —— 物理模型：字段、索引、约束
2. 同步 `model/create-table-pgsql.sql` —— PD 导出的建表脚本
3. 新增 `oss-svr/migrations/pgsql/<时间戳>_alter-table.sql` —— 把已存在的库收敛过去

索引与约束只落在 PDM，不落 LDM（逻辑模型不承载物理索引，`grep o:Index model/oss.ldm` 为 0）。
唯一约束名必须能被框架回查：单列 `ak_{列名}_{表名}`，复合 `ak_{列1_and_列2}_{表名}`。
名字对不上不会 500（`dao_error` 会兜底成「约束 ak_xxx」），但排查时看不出是哪一列。

迁移在**事务内**执行，所以用不了 `CREATE INDEX CONCURRENTLY`。大表先手工并发建好同名索引，
迁移里的 `if not exists` 会自动跳过。建模操作细节见 `doc/PowerDesigner建模指南/PowerDesigner建模指南.adoc`。

## 质量门

```bash
cargo check    --workspace --all-targets --offline
cargo test     --workspace --offline
cargo clippy   --workspace --all-targets --offline -- -D warnings
cargo metadata --offline --locked
```

`Cargo.lock` 已提交：应用仓要锁依赖，否则重新编译会拿到与验证时不同的框架版本。
本地联调 robotech / idworker / wheel-rs 靠根 `Cargo.toml` 的 `[patch.crates-io]` 指路径，
`--offline` 才不会去 crates.io 拉 `1.17.0` 的发布版。

## 两个手写文件（为什么不用宏）

| 文件 | 为什么手写 |
|---|---|
| `oss-svr/src/svc/oss_file_svc.rs` | `#[svc]` 生成的是**单表 CRUD**；上传 / 下载不是 CRUD —— 要读 multipart、写磁盘、自己划事务边界。它做的是**编排**三个生成的 svc（`OssBucketSvc` / `OssObjSvc` / `OssObjRefSvc`），不是替代它们 |
| `oss-api-client/src/api_client/oss_file_api_client.rs` | `#[feign]` 按实体名生成一组 `XxxDto` 的 CRUD 方法，而上传是 multipart、下载返回字节流，两者都不在宏的模型里 |

其余 `*Svc` / `*Ctrl` / `*Router` / `*ApiClient` 全部由宏生成，不要手写。

## 许可证

MIT，详见 [LICENSE](LICENSE)。
