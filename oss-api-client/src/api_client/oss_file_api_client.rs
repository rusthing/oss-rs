use anyhow::anyhow;
use reqwest::header::{HeaderMap, HeaderValue};
use robotech::api::Ro;
use robotech::api_client::ApiClientError;
use robotech::cst::user_id_cst::USER_ID_HEADER_NAME;
use robotech::micro_svc::FeignApiClient;
use std::fmt::Display;

/// # 文件接口客户端（手写，不走 `#[feign]`）
///
/// `#[feign]` 按实体名生成一组「`XxxDto` 进、`Vo` 出」的 CRUD 方法，文件接口两条都不符合：
///
/// * **上传**是 `multipart/form-data`，且有字段顺序要求（`file` 必须放在最后）；
/// * **下载 / 预览**返回原始字节流，没有 `Ro<Vo>` 外壳。
///
/// 所以这里手写，只复用 [`FeignApiClient`] 的连接、超时与错误映射；
/// 身份头在 [`Self::build_headers`] 里统一拼，不必每个方法重复一遍。
pub struct OssFileApiClient {
    client: FeignApiClient,
}

impl OssFileApiClient {
    /// 与 `#[feign]` 生成的 `build_headers` 等价：身份头统一在这里拼，不必每个方法重复一遍。
    fn build_headers(current_user_id: u64) -> Result<HeaderMap, ApiClientError> {
        let mut headers = HeaderMap::new();
        headers.insert(
            USER_ID_HEADER_NAME,
            HeaderValue::from_str(current_user_id.to_string().as_str())
                .map_err(|e| anyhow!("current_user_id: {}", e))?,
        );
        Ok(headers)
    }
    pub fn new(client: FeignApiClient) -> Self {
        Self { client }
    }

    pub async fn upload_file(
        &self,
        bucket: &str,
        file_path: &str,
        file_name: &str,
        current_user_id: u64,
    ) -> Result<Ro<serde_json::Value>, ApiClientError> {
        let url = format!("/oss/file/upload/{}", bucket);
        // 服务端按 multipart 字段顺序读取，file 必须最后：fileName 先到位，
        // 才能作为这条引用的用户可见名（否则只能退回 part 自带文件名）。
        let form = reqwest::multipart::Form::new()
            .text("fileName", file_name.to_string())
            .file("file", file_path)
            .await
            .map_err(|e| ApiClientError::ReadFile(url.clone(), e))?;
        let headers = Self::build_headers(current_user_id)?;

        self.client.multipart(&url, form, Some(&headers)).await
    }

    pub async fn upload_file_content(
        &self,
        bucket: &str,
        file_name: &str,
        data: Vec<u8>,
        current_user_id: u64,
    ) -> Result<Ro<serde_json::Value>, ApiClientError> {
        let url = format!("/oss/file/upload/{}", bucket);
        // 与 `upload_file` 保持同一份契约：fileName 必须在 file 之前（服务端按字段顺序读）
        let part = reqwest::multipart::Part::bytes(data).file_name(file_name.to_string());
        let form = reqwest::multipart::Form::new()
            .text("fileName", file_name.to_string())
            .part("file", part);
        let headers = Self::build_headers(current_user_id)?;
        self.client.multipart(&url, form, Some(&headers)).await
    }

    /// # 秒传：只报指纹，不传内容
    ///
    /// 服务端按 `hash + size` 查已存在的对象，命中就直接建一条新引用返回；
    /// **整个请求没有 file part**，所以不占上传带宽。
    ///
    /// ## 参数
    /// * `bucket` - 桶名
    /// * `file_name` - 用户可见的文件名（决定扩展名与是否可预览）
    /// * `hash` - 文件内容的 SHA-256（小写 hex），必须与当初真实上传时一致
    /// * `size` - 文件字节数
    /// * `current_user_id` - 操作人
    ///
    /// ## 返回值
    /// * `Ok(Ro)` - 命中：`Ro.msg` 是「上传成功（秒传）」
    /// * `Err` / 非成功 `Ro` - 未命中（指纹对不上），调用方要退回
    ///   [`Self::upload_file`] / [`Self::upload_file_content`] 真正传一次内容
    pub async fn upload_instant(
        &self,
        bucket: &str,
        file_name: &str,
        hash: &str,
        size: u64,
        current_user_id: u64,
    ) -> Result<Ro<serde_json::Value>, ApiClientError> {
        let url = format!("/oss/file/upload/{}", bucket);
        // 没有 file part：三个字段的顺序不重要，但保持与真实上传一致更不容易踩坑
        let form = reqwest::multipart::Form::new()
            .text("fileName", file_name.to_string())
            .text("hash", hash.to_string())
            .text("size", size.to_string());
        let headers = Self::build_headers(current_user_id)?;
        self.client.multipart(&url, form, Some(&headers)).await
    }

    pub async fn download_file(
        &self,
        obj_id: impl Display,
        current_user_id: u64,
    ) -> Result<Vec<u8>, ApiClientError> {
        let url = format!("/oss/file/download/{}", obj_id);
        let headers = Self::build_headers(current_user_id)?;
        self.client
            .get_bytes::<()>(&url, None, Some(&headers))
            .await
    }

    pub async fn preview_file(
        &self,
        obj_id: impl Display,
        current_user_id: u64,
    ) -> Result<Vec<u8>, ApiClientError> {
        let url = format!("/oss/file/preview/{}", obj_id);
        let headers = Self::build_headers(current_user_id)?;
        self.client
            .get_bytes::<()>(&url, None, Some(&headers))
            .await
    }
}
