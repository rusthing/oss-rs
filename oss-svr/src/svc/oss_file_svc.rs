use crate::config::{OssConfig, get_oss_config};
use crate::dao::OssObjRefDao;
use crate::dto::oss_bucket_dto::OssBucketQueryDto;
use crate::dto::oss_obj_dto::{OssObjAddDto, OssObjModifyDto};
use crate::dto::oss_obj_ref_dto::{OssObjRefAddDto, OssObjRefModifyDto};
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
use robotech::api::{Ro, U64};
use robotech::env::{APP_ENV, EnvError};
use robotech::macros::db_unwrap;
use robotech::svc::SvcError;
use sea_orm::ConnectionTrait;
use sha2::Digest;
use std::io::SeekFrom;
use std::path::{Component, Path, PathBuf};
use tokio::fs;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::io::ReaderStream;
use tracing::{debug, info, trace, warn};
use wheel_rs::file_utils::get_file_ext;
use wheel_rs::time_utils::now_ms;

pub struct OssFileSvc;

impl OssFileSvc {
    /// # 上传文件到指定的存储桶中
    ///
    /// 该函数负责将临时文件上传到系统中，并根据文件的哈希值和大小判断是否已存在相同文件。
    /// 如果文件已存在，则直接创建引用关系；否则将文件移动到指定位置并创建新的对象记录。
    ///
    /// ## 参数
    /// * `bucket` - 存储桶名称
    /// * `file_name` - 原始文件名
    /// * `file_size` - 文件大小（字节）
    /// * `hash` - 文件哈希值
    /// * `temp_file` - 包含文件内容的临时文件
    ///
    /// ## 返回值
    /// * `Ok(Ro<OssObjRefVo>)` - 上传成功，返回包含文件引用信息的结果对象
    /// * `Err(SvcError)` - 上传失败，返回错误信息
    ///
    /// ## 错误处理
    /// * 如果存储桶不存在，返回警告信息
    /// * 如果文件操作或数据库操作失败，返回相应错误
    #[db_unwrap(transaction_required)]
    pub async fn upload<C>(
        bucket: &str,
        mut multipart: Multipart,
        current_user_id: U64,
        db: Option<&C>,
    ) -> Result<Ro<OssObjRefVo>, SvcError>
    where
        C: ConnectionTrait,
    {
        let oss_config = get_oss_config()?;

        // 桶名会被拼进磁盘路径，必须先确认它是一个普通路径片段：
        // `..`、绝对路径、分隔符都会让文件写到存储根目录之外。
        Self::validate_bucket_segment(bucket)?;

        // 获取存储桶
        let one_bucket = match OssBucketSvc::get_by_query_dto(
            OssBucketQueryDto::builder()
                .name(bucket.to_string())
                .build(),
            Some(db),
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
                    // 优先用 fileName 字段（用户可见名），没有再退回 part 自带的文件名。
                    let file_name = file_name_provided
                        .as_deref()
                        .or_else(|| field.file_name())
                        .ok_or_else(|| validator::ValidationError::new("上传文件没有文件名"))?
                        .to_string();

                    // 根据hash和size判断，如果对象已存在，则直接返回对象信息
                    let obj_vo = if let (Some(hash_provided), Some(file_size_provided)) =
                        (&hash_provided, &file_size_provided)
                    {
                        let file_size_provided: U64 = (*file_size_provided).into();
                        OssObjSvc::get_by_hash_and_size(
                            hash_provided,
                            &file_size_provided,
                            Some(db),
                        )
                        .await?
                        .extra
                    } else {
                        None
                    };

                    let now = Utc::now();
                    let ext = get_file_ext(&file_name);

                    // 判断对象是否存在
                    let (obj_exists, obj_id, new_file_path) = if let Some(obj_vo) = obj_vo {
                        info!("对象已存在，直接返回对象信息");
                        // 如果已经上传过该文件，则直接返回之前的对象ID和存放路径
                        (true, obj_vo.id, obj_vo.path)
                    } else {
                        // 如果未上传过该文件，则新增对象，并返回新对象ID和新文件的存放路径
                        let obj_id = idworker::next_id()?;
                        // 根据当前时间，创建yyyy/MM/dd/HH的目录，并将文件存入此目录中
                        let local_datetime = now.with_timezone(&Local);
                        let date_path = local_datetime
                            .format(&oss_config.file_dir_format)
                            .to_string();

                        let storage_dir = APP_ENV
                            .get()
                            .ok_or(EnvError::GetAppEnv())?
                            .app_dir
                            .join(&oss_config.file_root_dir)
                            .join(bucket)
                            .join(&date_path);
                        fs::create_dir_all(&storage_dir).await?;
                        let new_file_path = storage_dir
                            .join(obj_id.to_string())
                            .as_path()
                            .to_str()
                            .ok_or_else(|| std::io::Error::other("Invalid file path"))?
                            .to_string();

                        // 新增对象
                        let completed = false;
                        let oss_obj_add_dto = OssObjAddDto::builder()
                            .id(obj_id.into())
                            .path(new_file_path.to_string())
                            .completed(completed)
                            ._current_user_id(current_user_id)
                            ._current_ms(now_ms.into())
                            .build();

                        debug!("新增对象: {:?}", oss_obj_add_dto);
                        let add_ro = OssObjSvc::add(oss_obj_add_dto, Some(db)).await?;
                        if let Some(obj_vo) = add_ro.extra {
                            (false, obj_vo.id, new_file_path)
                        } else {
                            return Err(SvcError::Runtime(anyhow!("新增对象失败")));
                        }
                    };

                    // 新增对象引用
                    let (obj_ref_ro, obj_ref_id) = Self::create_ref(
                        one_bucket.id,
                        &file_name,
                        ext,
                        obj_id,
                        current_user_id,
                        now_ms,
                        Some(db),
                    )
                    .await?;

                    if !obj_exists {
                        let (file_size_computed, hash_computed) = Self::receive_and_write(
                            &hash_provided,
                            &file_size_provided,
                            field,
                            &new_file_path,
                            oss_config.as_ref(),
                        )
                        .await?;

                        // 写完文件时最后再检查一次文件大小和hash是否已经存在
                        let oss_obj_vo = OssObjSvc::get_by_hash_and_size(
                            &hash_computed,
                            &file_size_computed.into(),
                            Some(db),
                        )
                        .await?
                        .extra;

                        if let Some(oss_obj_vo) = oss_obj_vo {
                            warn!(
                                "在上传完成后发现文件已存在，删除上传文件，引用的对象指向已存在的对象"
                            );
                            fs::remove_file(new_file_path).await?;
                            OssObjRefSvc::modify(
                                OssObjRefModifyDto::builder()
                                    .id(obj_ref_id)
                                    .obj_id(oss_obj_vo.id)
                                    ._current_user_id(current_user_id)
                                    ._current_ms(now_ms.into())
                                    .build(),
                                Some(db),
                            )
                            .await?;
                        } else {
                            // 文件已上传完成，修改对象信息的hash、文件大小、是否完成
                            let completed = true;
                            OssObjSvc::modify(
                                OssObjModifyDto::builder()
                                    .id(obj_id)
                                    .hash(Some(hash_computed))
                                    .size(Some(file_size_computed.into()))
                                    .completed(completed)
                                    ._current_user_id(current_user_id)
                                    ._current_ms(now_ms.into())
                                    .build(),
                                Some(db),
                            )
                            .await?;
                        }
                    }
                    return Ok(obj_ref_ro.msg("上传成功".to_string()));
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
            let obj_vo = OssObjSvc::get_by_hash_and_size(hash, &(*file_size).into(), Some(db))
                .await?
                .extra;
            if let Some(obj_vo) = obj_vo {
                info!("对象已存在（仅上报指纹，未传文件内容），直接建引用");
                let ext = get_file_ext(file_name);
                let (obj_ref_ro, _) = Self::create_ref(
                    one_bucket.id,
                    file_name,
                    ext,
                    obj_vo.id,
                    current_user_id,
                    now_ms,
                    Some(db),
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
    /// 引用记录 + 引用 id（上传完成后若发现内容重复，要用它改指向）
    #[allow(clippy::result_large_err)]
    async fn create_ref<C>(
        bucket_id: U64,
        file_name: &str,
        ext: Option<String>,
        obj_id: U64,
        current_user_id: U64,
        now_ms: u64,
        db: Option<&C>,
    ) -> Result<(Ro<OssObjRefVo>, U64), SvcError>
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
        Ok((obj_ref_ro, obj_ref_id.into()))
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

        // 解析Range头：格式为 "bytes=start-end" 或 "bytes=start-"
        let (start, mut end) = match headers.get(header::RANGE) {
            Some(range) => Self::parse_range(range)?,
            // 如果没有Range头，则返回整个文件
            None => (None, None),
        };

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
        let (chunk_size, body) = if let Some(start_pos) = start {
            // 空文件没有可返回的区间；`file_size - 1` 在空文件上会 u64 下溢。
            if file_size == 0 || start_pos >= file_size {
                Err(validator::ValidationError::new("起始位置超过了文件末尾"))?;
            }
            // 结束位置缺省为文件末尾；显式给得比文件大时按文件末尾截断（RFC 9110 允许）。
            let end_pos = match end {
                Some(end_pos) => {
                    if end_pos < start_pos {
                        Err(validator::ValidationError::new("结束位置小于起始位置"))?;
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

    #[allow(clippy::result_large_err)]
    fn parse_range(range: &HeaderValue) -> Result<(Option<u64>, Option<u64>), SvcError> {
        // "bytes=500-999"  → (500, 999)
        // "bytes=500-"     → (500, total-1)
        let range = range
            .to_str()
            .map_err(|_| validator::ValidationError::new("无效的Range格式"))?;
        let range = range
            .strip_prefix("bytes=")
            .ok_or_else(|| validator::ValidationError::new("无效的Range格式"))?;

        let parts: Vec<&str> = range.split('-').collect();
        let start = Some(
            parts
                .first()
                .ok_or_else(|| validator::ValidationError::new("无效的Range格式"))?
                .parse::<u64>()
                .map_err(|_| validator::ValidationError::new("无效的Range格式"))?,
        );
        let end = if parts.len() > 1 && !parts[1].is_empty() {
            // len>1，【1]取法没问题
            Some(
                parts[1]
                    .parse::<u64>()
                    .map_err(|_| validator::ValidationError::new("无效的Range格式"))?,
            )
        } else {
            None
        };

        Ok((start, end))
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
