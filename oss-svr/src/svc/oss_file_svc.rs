use crate::config::{OssConfig, get_oss_config};
use crate::dao::OssObjRefDao;
use crate::dto::oss_bucket_dto::OssBucketQueryDto;
use crate::dto::oss_obj_dto::{OssObjAddDto, OssObjModifyDto};
use crate::dto::oss_obj_ref_dto::OssObjRefAddDto;
use crate::svc::OssBucketSvc;
use crate::svc::OssObjRefSvc;
use crate::svc::OssObjSvc;
use crate::vo::{OssObjRefExVo, OssObjRefVo};
use anyhow::anyhow;
use axum::body::Body;
use axum::extract::Multipart;
use axum::extract::multipart::Field;
use axum::http::{HeaderMap, HeaderValue, header};
use chrono::{Local, Utc};
use regex::Regex;
use robotech::api::{Ro, U64};
use robotech::dao::{begin_transaction, commit_transaction};
use robotech::env::{APP_ENV, EnvError};
use robotech::macros::db_unwrap;
use robotech::svc::SvcError;
use sea_orm::{ConnectionTrait, DbConn};
use sha2::Digest;
use std::borrow::Cow;
use std::io::SeekFrom;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use tokio::fs;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::io::ReaderStream;
use tracing::{debug, info, trace, warn};
use wheel_rs::file_utils::get_file_ext;
use wheel_rs::time_utils::now_ms;

/// # 文件上传 / 下载（手写 svc，不走 `#[svc]`）
///
/// `#[svc]` 生成的是**单表 CRUD**（`add` / `modify` / `del_by_id` / `page_by_query_dto` …），
/// 而这里的两件事都不在它的模型里：
///
/// * **上传**要读 multipart、写磁盘、校验 hash / size，还要自己划事务边界 ——
///   文件 I/O 不能包在事务里（见 [`OssFileSvc::store_uploaded_file`]）。
/// * **下载**要处理 Range、返回字节流，而不是返回一个 DTO。
///
/// 所以它是**编排层**：桶、对象、引用三张表的读写都委托给生成的
/// `OssBucketSvc` / `OssObjSvc` / `OssObjRefSvc`，这里只负责把「文件」与「库」对齐。
/// 不要为了「统一」把它改成 `#[svc]`：那会生成一套用不上的 CRUD，而且
/// `#[db_unwrap(transaction_required)]` 恰好会把落盘塞进事务 —— 就是要修的那个问题。
pub struct OssFileSvc;

impl OssFileSvc {
    /// # 上传文件到指定的存储桶中
    ///
    /// 收 multipart 表单，按 `(size, hash)` 去重后落盘并建引用。两种形态：
    ///
    /// * **带 `file`**：落盘 + 入库，流程见 [`Self::store_uploaded_file`]。
    ///   这条路径**一律以服务端实际收到的字节为准**：不再像以前那样「看到客户端声明的
    ///   hash 命中就提前返回、根本不读 body」。想省带宽请走秒传（不带 `file`），
    ///   想省磁盘本来也省不了 —— 客户端反正已经把内容发过来了。
    /// * **不带 `file`（秒传）**：只报指纹，命中已有对象就直接建引用，一个字节都不收。
    ///
    /// 文件 I/O 不落在任何数据库事务里 —— 这是本方法最要紧的性质，见
    /// [`Self::store_uploaded_file`] 的事务边界一节。
    ///
    /// ## 参数
    /// * `bucket` - 存储桶名称
    /// * `multipart` - 上传表单：`fileName`（用户可见名）、`hash`、`size` 三个文本字段，
    ///   以及**必须放在最后**的 `file` 内容字段
    /// * `current_user_id` - 操作人
    ///
    /// ## 返回值
    /// * `Ok(Ro<OssObjRefVo>)` - 上传成功（含秒传），返回新建的引用
    /// * `Err(SvcError)` - 上传失败
    ///
    /// ## 错误处理
    /// * 存储桶不存在 / 已禁用：`Ro::warn`（不是错误，与框架「查不到就 warn」一致）
    /// * 桶名不是单层普通路径片段：`Validation`
    /// * 没有 `file` 且 `hash`/`size` 没命中已有对象：`Runtime`，提示客户端带 file 重传
    /// * 大小 / hash 与客户端声明不符：`Runtime`，同时删掉已写入的文件
    ///
    /// ## 为什么没有 `db` 参数
    ///
    /// 这是全仓**唯一**既要写文件又要写库的入口，而文件系统与数据库没有共同事务，
    /// 边界只能由它自己划（见 [`Self::store_uploaded_file`]）。留着 `db: Option<&C>`
    /// 会让调用方以为「可以把上传塞进我的事务里」—— 那恰好是要修的问题：
    /// 300MiB 的 `write_all` 全在事务内，连接与行锁一直占到上传结束。
    #[allow(clippy::result_large_err)]
    pub async fn upload(
        bucket: &str,
        mut multipart: Multipart,
        current_user_id: U64,
    ) -> Result<Ro<OssObjRefVo>, SvcError> {
        let oss_config = get_oss_config()?;

        // 桶名会被拼进磁盘路径，必须先确认它是一个普通路径片段：
        // `..`、绝对路径、分隔符都会让文件写到存储根目录之外。
        Self::validate_bucket_segment(bucket)?;

        // 获取存储桶。桶信息是只读的，用池连接查一次就够，不进任何事务 ——
        // 后面的文件落盘要花几十秒，没必要让一个连接陪着。
        let db_conn = robotech::db::get_db_conn()?;
        let one_bucket = match OssBucketSvc::get_by_query_dto(
            OssBucketQueryDto::builder()
                .name(bucket.to_string())
                .build(),
            Some(db_conn.as_ref()),
        )
        .await?
        .extra
        {
            Some(bucket) => bucket,
            None => return Ok(Ro::warn(format!("未找到存储桶<{}>", bucket))),
        };

        if !one_bucket.enabled {
            return Ok(Ro::warn(format!("存储桶<{}>已禁用", bucket)));
        }

        let now_ms = now_ms();
        let mut hash_provided = None;
        let mut file_size_provided = None;
        // 展示名与文件内容分开传：文件 part 只在最后出现一次，
        // 客户端可以先用 fileName 指定用户看到的名称。
        let mut file_name_provided = None;
        // XXX 注意: 前端上传文件时，file参数必须放在最后
        while let Some(field) = multipart.next_field().await? {
            match field.name() {
                Some("fileName") => {
                    file_name_provided = Some(field.text().await?);
                }
                Some("hash") => {
                    hash_provided = Some(field.text().await?);
                }
                Some("size") => {
                    file_size_provided = Some(
                        field
                            .text()
                            .await?
                            .parse::<u64>()
                            .map_err(|_| validator::ValidationError::new("文件大小格式错误"))?,
                    );
                }
                Some("file") => {
                    // 完整性校验字段必须成对出现，且都在 file 之前到达：
                    // 服务端遇到 file 就直接读完整个请求体，之后到达的 hash/size
                    // 根本不会被解析。若只放行「有其一」的组合，调用方以为传了
                    // 指纹就会被静默跳过校验，等于声明的完整性保护失效。
                    // 约定：不传指纹（服务端自己算 hash）合法；传则 hash + size 都要有。
                    if hash_provided.is_some() != file_size_provided.is_some() {
                        return Err(validator::ValidationError::new(
                            "hash 与 size 必须同时提供，且都排在 file 字段之前",
                        )
                        .into());
                    }

                    // 优先用 fileName 字段（用户可见名），没有再退回 part 自带的文件名。
                    let file_name = file_name_provided
                        .as_deref()
                        .or_else(|| field.file_name())
                        .ok_or_else(|| validator::ValidationError::new("上传文件没有文件名"))?
                        .to_string();

                    // `file` 按约定放在最后，收到它就不会再有别的字段，整个请求到此结束。
                    return Self::store_uploaded_file(
                        one_bucket.id,
                        bucket,
                        &file_name,
                        &hash_provided,
                        &file_size_provided,
                        field,
                        current_user_id,
                        now_ms,
                        oss_config.as_ref(),
                        db_conn.as_ref(),
                    )
                    .await;
                }
                _ => {}
            }
        }

        // 秒传：multipart 里只有 fileName / hash / size，**没有 file part**。
        //
        // 原来这条路径会直接掉到「上传文件为空」，等于要求客户端「必须把文件流也发上来」——
        // 那样秒传只剩「省磁盘」，一点都不省带宽，而且服务端不读 body 就返回，
        // 客户端还在发流式数据时连接就被丢弃了。真正的秒传应当是「只报指纹、不传内容」。
        if let (Some(file_name), Some(hash), Some(file_size)) =
            (&file_name_provided, &hash_provided, &file_size_provided)
        {
            let obj_vo =
                OssObjSvc::get_by_hash_and_size(hash, &(*file_size).into(), Some(db_conn.as_ref()))
                    .await?
                    .extra;
            if let Some(obj_vo) = obj_vo {
                info!("对象已存在（仅上报指纹，未传文件内容），直接建引用");
                let ext = get_file_ext(file_name);
                let obj_ref_ro = Self::create_ref(
                    one_bucket.id,
                    file_name,
                    ext,
                    obj_vo.id,
                    current_user_id,
                    now_ms,
                    Some(db_conn.as_ref()),
                )
                .await?;
                return Ok(obj_ref_ro.msg("上传成功（秒传）".to_string()));
            }
            // 指纹没命中就说明「内容确实没上传」：这时不能靠 fileName 凭空建引用，
            // 必须让客户端重发一次带 file 的请求。
            return Err(SvcError::Runtime(anyhow!(
                "没有收到文件内容，且 hash/size 未命中已有对象，请带上 file 重新上传"
            )));
        }
        Err(validator::ValidationError::new("上传文件为空"))?
    }

    /// # 落盘并入库（一次真实上传的完整流程）
    ///
    /// ## 事务边界
    ///
    /// 文件系统与数据库没有共同事务，所以这里**不让文件 I/O 落在任何事务里**：
    ///
    /// 1. 短事务一：插入 `completed = false` 的占位行。此刻 `hash` / `size` 还是 NULL，
    ///    既不会被去重查询命中（那是按 hash+size 查的），也不会撞 `(size, hash)`
    ///    唯一约束（Postgres 的唯一索引不约束 NULL）。
    /// 2. 无事务：把 multipart 字节流写进最终路径，边写边算 hash 与 size。
    ///    几百 MiB 的上传在这一段里不占连接、不持锁。
    /// 3. 短事务二：命中已有对象就把引用指过去、删掉占位行；否则补上 hash/size、
    ///    置 `completed = true`，再建引用。
    ///
    /// ## 为什么先写行、后写文件
    ///
    /// 中间任何一步失败，留下的都是「`completed = false` 且没有引用」的行 ——
    /// 正是孤儿清理任务（`wkr/orphan_wkr.rs`）认得的状态，宽限期过后连行带文件
    /// 一起回收。反过来「先写文件、后建行」一旦崩溃，留下的是**没有任何行指向的
    /// 文件**：那种垃圾没有任何任务能发现，只能靠人工翻目录。
    ///
    /// ## 参数
    /// * `bucket_id` - 桶 id
    /// * `bucket_name` - 桶名（参与磁盘路径拼接，调用方已校验过是单层路径片段）
    /// * `file_name` - 用户可见的文件名
    /// * `hash_provided` / `file_size_provided` - 客户端声明的指纹，用于校验内容
    /// * `field` - `file` 字段本身（字节流）
    /// * `current_user_id` - 操作人
    /// * `now_ms` - 本次请求的服务端时间戳
    /// * `oss_config` - 存储配置
    /// * `db` - 数据库连接池；短事务由本方法自己开
    #[allow(clippy::result_large_err)]
    #[allow(clippy::too_many_arguments)]
    async fn store_uploaded_file(
        bucket_id: U64,
        bucket_name: &str,
        file_name: &str,
        hash_provided: &Option<String>,
        file_size_provided: &Option<u64>,
        field: Field<'_>,
        current_user_id: U64,
        now_ms: u64,
        oss_config: &OssConfig,
        db: &DbConn,
    ) -> Result<Ro<OssObjRefVo>, SvcError> {
        // 对象 id 与最终路径都不依赖文件内容，落盘前就能定下来；
        // 建目录也放在事务之外 —— 磁盘满或权限错不该占着一个数据库连接。
        let obj_id = idworker::next_id()?;
        let date_path = Utc::now()
            .with_timezone(&Local)
            .format(&oss_config.file_dir_format)
            .to_string();
        let storage_dir = APP_ENV
            .get()
            .ok_or(EnvError::GetAppEnv())?
            .app_dir
            .join(&oss_config.file_root_dir)
            .join(bucket_name)
            .join(&date_path);
        fs::create_dir_all(&storage_dir).await?;
        let file_path = storage_dir
            .join(obj_id.to_string())
            .to_str()
            .ok_or_else(|| std::io::Error::other("Invalid file path"))?
            .to_string();

        // 把「占位 → 落盘 → 定稿」整段包进一个 async 块，任何一步 `?` 失败都走
        // 下面的统一收尾。落盘是多步 I/O：客户端断流（field.chunk()）、磁盘满
        // （file.write_all()）、去重查询失败、定稿事务失败，任何一处提前返回，
        // 之前都会留下「没有任何行指向的文件」—— 那种垃圾孤儿清理根本发现不了，
        // 反复断传就能打满磁盘。用统一收尾保证失败路径一定删文件 + 删占位行。
        let outcome: Result<Ro<OssObjRefVo>, SvcError> = async {
            // 短事务一：占位
            let tx = begin_transaction(db).await?;
            let add_ro = OssObjSvc::add(
                OssObjAddDto::builder()
                    .id(obj_id.into())
                    .path(file_path.clone())
                    .completed(false)
                    ._current_user_id(current_user_id)
                    ._current_ms(now_ms.into())
                    .build(),
                Some(&tx),
            )
            .await?;
            if add_ro.extra.is_none() {
                return Err(SvcError::Runtime(anyhow!("新增对象失败")));
            }
            commit_transaction(tx).await?;

            // 落盘：这一段没有任何事务
            let (file_size_computed, hash_computed) = Self::receive_and_write(
                hash_provided,
                file_size_provided,
                field,
                &file_path,
                oss_config,
            )
            .await?;

            // 内容落定后才知道 hash：查一下是不是别人先传了同样的内容。
            let existing =
                OssObjSvc::get_by_hash_and_size(&hash_computed, &file_size_computed.into(), Some(db))
                    .await?
                    .extra;

            // 命中已有对象时先删掉自己这份，再开事务。删除失败就直接返回错误：
            // 此时占位行还在、文件可能还在，统一收尾能兜住；反过来把删除放进事务里，
            // 一旦提交失败就会留下「行回滚了、文件已经没了」的空指向。
            if existing.is_some() {
                warn!("上传完成后发现相同内容已存在，删除本次写入的文件，引用指向已有对象");
                fs::remove_file(&file_path).await?;
            }

            // 短事务二：定稿
            let tx = begin_transaction(db).await?;
            let obj_ref_ro = match existing {
                Some(existing) => {
                    let obj_ref_ro = Self::create_ref(
                        bucket_id,
                        file_name,
                        get_file_ext(file_name),
                        existing.id,
                        current_user_id,
                        now_ms,
                        Some(&tx),
                    )
                    .await?;
                    // 占位行没有任何引用，删掉，不必等孤儿清理
                    OssObjSvc::del_by_id(obj_id.into(), Some(&tx)).await?;
                    obj_ref_ro
                }
                None => {
                    OssObjSvc::modify(
                        OssObjModifyDto::builder()
                            .id(obj_id.into())
                            .hash(Some(hash_computed))
                            .size(Some(file_size_computed.into()))
                            .completed(true)
                            ._current_user_id(current_user_id)
                            ._current_ms(now_ms.into())
                            .build(),
                        Some(&tx),
                    )
                    .await?;
                    Self::create_ref(
                        bucket_id,
                        file_name,
                        get_file_ext(file_name),
                        obj_id.into(),
                        current_user_id,
                        now_ms,
                        Some(&tx),
                    )
                    .await?
                }
            };
            commit_transaction(tx).await?;

            Ok(obj_ref_ro.msg("上传成功".to_string()))
        }
        .await;

        if outcome.is_err() {
            // 统一收尾：删已写入的文件（可能从未创建或已被 receive_and_write 删掉，
            // NotFound 属正常）+ 删占位行。两步都尽力而为，不覆盖原始错误。
            match fs::remove_file(&file_path).await {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => warn!("清理上传失败的文件 {file_path} 失败：{error}"),
            }
            Self::discard_placeholder(db, obj_id).await;
        }

        outcome
    }

    /// # 尽力删掉失败上传留下的占位行
    ///
    /// 删不掉也不影响返回给调用方的错误：这行 `completed = false` 且没有任何引用，
    /// 孤儿清理任务在宽限期后会把它（和可能残留的文件）一起回收。
    async fn discard_placeholder(db: &DbConn, obj_id: u64) {
        if let Err(error) = OssObjSvc::del_by_id(obj_id.into(), Some(db)).await {
            warn!("删除上传失败的占位对象 {obj_id} 未成功，留待孤儿清理：{error}");
        }
    }

    /// # 新建一条对象引用
    ///
    /// 把「引用名 / 预览地址 / 下载地址」的拼装集中在一处：正常上传与秒传（multipart 里
    /// 不带 file）都要建引用，两处各写一遍迟早会漂移 —— 预览地址的前缀和
    /// `download_url` 的格式必须与 `parse_obj_id` 的正则保持一致。
    ///
    /// ## 参数
    /// * `bucket_id` - 桶 id
    /// * `file_name` - 用户可见的文件名
    /// * `ext` - 扩展名（决定是否可预览、预览地址带不带后缀）
    /// * `obj_id` - 指向的对象 id
    /// * `current_user_id` - 操作人
    /// * `now_ms` - 本次请求的服务端时间戳（同一请求内各表用同一个值）
    /// * `db` - 数据库连接
    ///
    /// ## 返回值
    /// 新建的引用记录
    #[allow(clippy::result_large_err)]
    async fn create_ref<C>(
        bucket_id: U64,
        file_name: &str,
        ext: Option<String>,
        obj_id: U64,
        current_user_id: U64,
        now_ms: u64,
        db: Option<&C>,
    ) -> Result<Ro<OssObjRefVo>, SvcError>
    where
        C: ConnectionTrait,
    {
        let obj_ref_id = idworker::next_id()?;
        let (obj_ref_name, preview_url) = if Self::is_previewable(&ext)
            && let Some(ext) = &ext
        {
            let obj_ref_name = format!("{}.{}", obj_ref_id, ext);
            let preview_url = Some(format!("/oss/file/preview/{}", obj_ref_name));
            (obj_ref_name, preview_url)
        } else {
            (obj_ref_id.to_string(), None)
        };
        let download_url = format!("/oss/file/download/{}", obj_ref_name);
        let oss_obj_ref_add_dto = OssObjRefAddDto::builder()
            .id(obj_ref_id.into())
            .name(file_name.to_string())
            .bucket_id(bucket_id)
            .obj_id(obj_id)
            .ext(ext)
            .download_url(download_url)
            .preview_url(preview_url)
            ._current_user_id(current_user_id)
            ._current_ms(now_ms.into())
            .build();
        debug!("新增对象引用: {:?}", oss_obj_ref_add_dto);
        let obj_ref_ro = OssObjRefSvc::add(oss_obj_ref_add_dto, db).await?;
        Ok(obj_ref_ro)
    }

    /// # 下载文件
    ///
    /// 该函数负责根据对象引用ID下载文件内容，支持断点续传功能，可以指定下载文件的特定范围
    ///
    /// ## 参数
    /// * `obj_ref_id` - 对象引用ID
    /// * `ext` - 文件扩展名
    /// * `start` - 下载起始位置（可选）
    /// * `end` - 下载结束位置（可选）
    ///
    /// ## 返回值
    /// * `Ok((String, u64, u64, Vec<u8>, Option<u64>, Option<u64>))` - 下载成功，返回元组包含：
    ///   - 文件名
    ///   - 文件总大小
    ///   - 实际读取长度
    ///   - 文件内容数据
    ///   - 起始位置
    ///   - 结束位置
    /// * `Err(SvcError)` - 下载失败，返回错误信息
    ///
    /// ## 错误处理
    /// * 如果对象引用不存在或扩展名不匹配，返回 NotFound 错误
    /// * 如果文件读取过程中发生错误，返回相应错误
    #[db_unwrap]
    pub async fn download<C>(
        headers: HeaderMap,
        obj_ref_id: u64,
        mut ext: Option<String>,
        db: Option<&C>,
    ) -> Result<
        (
            String,
            Option<String>,
            u64,
            u64,
            Body,
            Option<u64>,
            Option<u64>,
        ),
        SvcError,
    >
    where
        C: ConnectionTrait,
    {
        let oss_config = get_oss_config()?;

        let obj_ref_vo: OssObjRefExVo = OssObjRefDao::get_ex_by_id(obj_ref_id.into(), db)
            .await?
            .map(|m| m.into())
            .ok_or(SvcError::NotFound(format!("id: {}", obj_ref_id)))?;

        if !obj_ref_vo.enabled {
            return Err(SvcError::NotFound(format!(
                "对象引用已禁用, id: {}",
                obj_ref_id
            )));
        }
        // 桶被禁用后，桶内所有内容 URL 都必须失效：上传侧会拒绝禁用桶，
        // 下载/预览却只看引用自身的 enabled，旧链接会继续可用（禁用形同虚设）。
        // 这里与上传侧口径对齐，返回 NotFound 而不暴露「桶被禁用」这一内部状态。
        if !obj_ref_vo.oss_bucket.enabled {
            return Err(SvcError::NotFound(format!(
                "对象引用所在存储桶已禁用, id: {}",
                obj_ref_id
            )));
        }

        // URL 里的扩展名是给人看的：非预览类型的下载地址本来就不带扩展名，
        // 不能把「没写」当成「写错了」。只有两边都带且不一致时才拒绝，
        // 避免有人把 .jpg 换成 .exe 复用同一个引用地址。
        if !Self::ext_matches(ext.as_deref(), obj_ref_vo.ext.as_deref()) {
            return Err(SvcError::NotFound(format!("id: {}", obj_ref_id)));
        }
        ext = obj_ref_vo.ext;

        // 读取文件指定范围内容。路径来自库表，仍要确认它落在存储根目录内，
        // 避免库里的脏数据把任意系统文件读出来。
        let storage_root = Self::storage_root(oss_config.as_ref())?;
        Self::ensure_within_storage_root(Path::new(&obj_ref_vo.oss_obj.path), &storage_root)?;

        let mut file = File::open(&obj_ref_vo.oss_obj.path).await?;
        let file_size = file.metadata().await?.len();

        // Range 解析与越界判断都放在拿到 file_size 之后：416 响应必须携带
        // `Content-Range: bytes */<file-size>`，早于此处无法给出文件总长。
        // 控制器通过 ValidationError.code == "range_not_satisfiable" 识别并
        // 映射为 416（框架默认把 Validation 一律映射为 400，见 ctrl_error）。
        let (start, mut end) = match headers.get(header::RANGE) {
            Some(range) => Self::parse_range(range).map_err(|_| Self::range_not_satisfiable(file_size))?,
            // 没有 Range 头则返回整个文件
            None => (None, None),
        };
        let (chunk_size, body) = if let Some(start_pos) = start {
            // 空文件没有可返回的区间；`file_size - 1` 在空文件上会 u64 下溢。
            if file_size == 0 || start_pos >= file_size {
                return Err(Self::range_not_satisfiable(file_size));
            }
            // 结束位置缺省为文件末尾；显式给得比文件大时按文件末尾截断（RFC 9110 允许）。
            let end_pos = match end {
                Some(end_pos) => {
                    if end_pos < start_pos {
                        return Err(Self::range_not_satisfiable(file_size));
                    }
                    end_pos.min(file_size - 1)
                }
                None => file_size - 1,
            };
            end = Some(end_pos);

            // 到这里已经保证 end_pos >= start_pos，不会下溢。
            let chunk_size = end_pos - start_pos + 1;
            file.seek(SeekFrom::Start(start_pos)).await?;

            // 用 Take 限制只读 chunk_size 字节，再包成流
            let limited = file.take(chunk_size);
            let buffer_size = oss_config.download_buffer_size.as_u64() as usize;
            let stream = ReaderStream::with_capacity(limited, buffer_size);
            let body = Body::from_stream(stream);
            (chunk_size, body)
        } else {
            // 将文件转为异步流
            let read_stream = ReaderStream::new(file);
            let body = Body::from_stream(read_stream);
            (file_size, body)
        };

        Ok((
            obj_ref_vo.name,
            ext,
            file_size,
            chunk_size,
            body,
            start,
            end,
        ))
    }

    #[allow(clippy::result_large_err)]
    async fn receive_and_write(
        hash_provided: &Option<String>,
        file_size_provided: &Option<u64>,
        mut field: Field<'_>,
        new_file_path: &str,
        oss_config: &OssConfig,
    ) -> Result<(u64, String), SvcError> {
        // 如果对象不存在，则开始接收 chunk
        let OssConfig {
            upload_file_limit_size,
            upload_buffer_size,
            ..
        } = oss_config;

        let buffer_size = upload_buffer_size.as_u64(); // 缓存总大小
        let mut file_size_computed: u64 = 0;
        let mut file = File::create(new_file_path).await?;
        let mut hasher = sha2::Sha256::new();
        let mut buffer = Vec::with_capacity(buffer_size as usize);
        // 分块写入，而非 .bytes() 一次性读取
        while let Some(chunk) = field.chunk().await? {
            let chunk_size = chunk.len() as u64;
            file_size_computed += chunk_size;
            if file_size_computed > upload_file_limit_size.as_u64() {
                fs::remove_file(new_file_path).await?;
                return Err(SvcError::Runtime(anyhow!(
                    "上传文件大小超出限制: {upload_file_limit_size}"
                )));
            }
            hasher.update(&chunk);
            // 缓存里可能攒着上几个小切片。下面两个分支会直接写本次切片，必须先把缓存
            // 落盘，否则字节会按「本次切片 → 之前的缓存」的顺序进文件：内容顺序错乱，
            // 客户端没带 hash 时服务端算出的 hash 对应的正是错乱后的内容，坏数据静默落库。
            if chunk_size >= buffer_size && !buffer.is_empty() {
                file.write_all(&buffer).await?;
                buffer.clear();
            }
            if chunk_size == buffer_size {
                trace!("切片大小 == 缓存大小，直接写入盘(没有用到缓存)");
                file.write_all(&chunk).await?;
            } else if chunk_size > buffer_size {
                trace!(
                    "切片大小 > 缓存大小，chunk按缓存大小分片处理，避免单次写入过大(这里也没有用到缓存)"
                );
                let mut chunk_start: usize = 0;
                while chunk_start < chunk_size as usize {
                    let chunk_end = (chunk_start + buffer_size as usize).min(chunk_size as usize);
                    let slice = &chunk[chunk_start..chunk_end];
                    file.write_all(slice).await?;
                    chunk_start = chunk_end;
                }
            } else {
                trace!("切片大小 < 缓存大小，攒够缓存满才写一次盘");
                let buffer_length = buffer.len() as u64; // 缓存实际大小
                let total_size = buffer_length + chunk_size; // 实际总大小 = 缓存实际大小 + 切片大小
                // 不能再写 `buffer_size - total_size`：缓存里已有 data 时，
                // 再加一个小于缓存大小的切片完全可能超过 buffer_size，u64 会下溢。
                if total_size < buffer_size {
                    // 还没攒满，继续放在缓存里
                    buffer.extend_from_slice(&chunk);
                } else if total_size == buffer_size {
                    // 刚好攒满，连同缓存一起写盘
                    buffer.extend_from_slice(&chunk);
                    file.write_all(&buffer).await?;
                    buffer.clear();
                } else {
                    // 缓存 + 切片超过缓存大小：先写走缓存，切片留作下一轮缓存
                    file.write_all(&buffer).await?;
                    buffer.clear();
                    buffer.extend_from_slice(&chunk);
                }
            }
        }
        // 写入剩余的缓存部分
        if !buffer.is_empty() {
            file.write_all(&buffer).await?;
        }

        if let Some(file_size_provided) = file_size_provided
            && file_size_provided != &file_size_computed
        {
            fs::remove_file(new_file_path).await?;
            return Err(SvcError::Runtime(anyhow!(
                "上传文件大小错误，请重新上传: {file_size_provided}->{file_size_computed}"
            )));
        }
        let hash_computed = hex::encode(hasher.finalize());
        if let Some(hash_provided) = hash_provided.clone()
            && hash_provided != hash_computed
        {
            fs::remove_file(new_file_path).await?;
            return Err(SvcError::Runtime(anyhow!(
                "上传文件内容校验错误，请重新上传: {hash_provided}->{hash_computed}"
            )));
        }
        Ok((file_size_computed, hash_computed))
    }

    /// # 构造「Range 无法满足」错误（416）
    ///
    /// 框架的 `CtrlError` 把 `SvcError::Validation` 一律映射为 400，没有 416
    /// 变体。这里用 `ValidationError.code` 作为约定标记，并把 `file_size` 放进
    /// params；控制器识别到这个 code 就返回 416 + `Content-Range: bytes */size`
    /// （RFC 9110 §14.4）。
    #[allow(clippy::result_large_err)]
    fn range_not_satisfiable(file_size: u64) -> SvcError {
        let mut error = validator::ValidationError::new("range_not_satisfiable");
        error.add_param(Cow::Borrowed("file_size"), &file_size);
        SvcError::Validation(error)
    }

    /// # 解析 Range 头（只接受单个区间）
    ///
    /// 仅接受 RFC 9110 的 `bytes=start-end` / `bytes=start-` 两种单段形式：
    /// 多段（`bytes=0-1,2-3`）、后缀区间（`bytes=-100`）、以及 `bytes=0-1-2`
    /// 这种多出一个连字符的写法全部拒绝。旧实现用 `split('-')` 取前两段，
    /// 会把 `0-1-2` 静默当成 `(0, 1)` 返回，属于解析错误。
    ///
    /// 这里只校验**语法**；越界（start 超过文件末尾、end < start）等拿到
    /// `file_size` 后的判断在 [`Self::download`] 中完成，统一返回 416。
    #[allow(clippy::result_large_err)]
    fn parse_range(range: &HeaderValue) -> Result<(Option<u64>, Option<u64>), SvcError> {
        static RANGE_RE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^bytes=([0-9]+)-([0-9]*)$").unwrap());

        let range = range
            .to_str()
            .map_err(|_| validator::ValidationError::new("invalid_range"))?;
        let captures = RANGE_RE
            .captures(range)
            .ok_or_else(|| validator::ValidationError::new("invalid_range"))?;
        let start = captures
            .get(1)
            .ok_or_else(|| validator::ValidationError::new("invalid_range"))?
            .as_str()
            .parse::<u64>()
            .map_err(|_| validator::ValidationError::new("invalid_range"))?;
        let end = captures
            .get(2)
            .map(|m| m.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.parse::<u64>())
            .transpose()
            .map_err(|_| validator::ValidationError::new("invalid_range"))?;

        Ok((Some(start), end))
    }

    /// # URL 扩展名与库里扩展名是否相容
    ///
    /// 缺省（URL 不带扩展名）视为相容；两边都有值时必须一致。
    fn ext_matches(url_ext: Option<&str>, stored_ext: Option<&str>) -> bool {
        match (url_ext, stored_ext) {
            (Some(url_ext), Some(stored_ext)) => url_ext == stored_ext,
            _ => true,
        }
    }

    /// # 存储根目录
    #[allow(clippy::result_large_err)]
    fn storage_root(oss_config: &OssConfig) -> Result<PathBuf, SvcError> {
        Ok(APP_ENV
            .get()
            .ok_or(EnvError::GetAppEnv())?
            .app_dir
            .join(&oss_config.file_root_dir))
    }

    /// # 确认文件路径落在存储根目录内
    ///
    /// `oss_obj.path` 来自库表，理论上都是由 [`Self::storage_root`] 拼出来的；
    /// 但仍然要在这里做一次包含性校验，避免脏数据或越权写入把 `/etc/passwd`
    /// 这类路径带进下载接口。
    #[allow(clippy::result_large_err)]
    fn ensure_within_storage_root(path: &Path, root: &Path) -> Result<(), SvcError> {
        // 部署目录本身可能是软链，根目录用 canonicalize 后的形式比较；
        // 根目录还没建出来（全新部署）时退回字面路径。
        let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let resolved = path
            .canonicalize()
            .map_err(|_| SvcError::NotFound(format!("文件不存在: {}", path.display())))?;
        if !resolved.starts_with(&root) {
            return Err(SvcError::NotFound(format!(
                "文件路径越界: {}",
                path.display()
            )));
        }
        Ok(())
    }

    /// # 校验桶名是一个普通路径片段
    ///
    /// 桶名会参与 `storage/<bucket>/<日期>/<id>` 的拼接，只允许单层普通名字；
    /// 绝对路径、`..`、`/`（以及 Windows 的 `\`）一律拒绝。
    #[allow(clippy::result_large_err)]
    fn validate_bucket_segment(bucket: &str) -> Result<(), SvcError> {
        let mut components = Path::new(bucket).components();
        let single_normal =
            matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none();
        if bucket.trim().is_empty() || bucket.contains('\\') || !single_normal {
            return Err(SvcError::Validation(validator::ValidationError::new(
                "存储桶名称不合法",
            )));
        }
        Ok(())
    }

    fn is_previewable(ext: &Option<String>) -> bool {
        ext.as_ref().is_some_and(|ext| {
            matches!(
                ext.as_str(),
                "jpg"
                    | "jpeg"
                    | "png"
                    | "gif"
                    | "webp"
                    | "svg"
                    | "pdf"
                    | "txt"
                    | "md"
                    | "mp3"
                    | "wav"
                    | "ogg"
                    | "aac"
                    | "flac"
                    | "mp4"
            )
        })
    }

    pub fn get_content_type_of_preview(ext: &Option<String>) -> Option<&'static str> {
        if let Some(ext) = ext {
            match ext.as_str() {
                "jpg" | "jpeg" => Some("image/jpeg"),
                "png" => Some("image/png"),
                "gif" => Some("image/gif"),
                "webp" => Some("image/webp"),
                "svg" => Some("image/svg+xml"),
                "pdf" => Some("application/pdf"),
                "txt" | "md" => Some("text/plain; charset=utf-8"),
                "mp3" => Some("audio/mpeg"),
                // 这几种不是 mp3，写错会让浏览器 / 播放器按错误容器解析
                "wav" => Some("audio/wav"),
                "ogg" => Some("audio/ogg"),
                "aac" => Some("audio/aac"),
                "flac" => Some("audio/flac"),
                "mp4" => Some("video/mp4"),
                _ => None,
            }
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(value: &'static str) -> HeaderValue {
        HeaderValue::from_static(value)
    }

    #[test]
    fn parses_closed_and_open_ended_range() {
        assert_eq!(
            OssFileSvc::parse_range(&range("bytes=0-99")).unwrap(),
            (Some(0), Some(99))
        );
        assert_eq!(
            OssFileSvc::parse_range(&range("bytes=500-")).unwrap(),
            (Some(500), None)
        );
    }

    #[test]
    fn rejects_malformed_range() {
        assert!(OssFileSvc::parse_range(&range("items=0-1")).is_err());
        assert!(OssFileSvc::parse_range(&range("bytes=abc-")).is_err());
        // 后缀区间（bytes=-100）目前不支持，必须显式报错而不是被当成 0 起点
        assert!(OssFileSvc::parse_range(&range("bytes=-100")).is_err());
    }

    #[test]
    fn bucket_must_be_a_single_normal_segment() {
        assert!(OssFileSvc::validate_bucket_segment("avatar").is_ok());
        assert!(OssFileSvc::validate_bucket_segment("a-b_1").is_ok());
        for bad in ["", " ", ".", "..", "../etc", "a/b", "/abs", "a\\b"] {
            assert!(
                OssFileSvc::validate_bucket_segment(bad).is_err(),
                "bucket {bad:?} 应当被拒绝"
            );
        }
    }

    #[test]
    fn url_extension_is_optional_but_must_match_when_present() {
        // 非预览类型的下载地址不带扩展名，必须放行
        assert!(OssFileSvc::ext_matches(None, Some("zip")));
        assert!(OssFileSvc::ext_matches(None, None));
        // 两边都有值时必须一致
        assert!(OssFileSvc::ext_matches(Some("jpg"), Some("jpg")));
        assert!(!OssFileSvc::ext_matches(Some("exe"), Some("jpg")));
    }
}
