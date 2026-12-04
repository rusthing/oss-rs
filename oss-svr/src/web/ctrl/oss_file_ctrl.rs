use crate::svc::OssFileSvc;
use crate::vo::OssObjRefVo;
use axum::extract::{Multipart, Path};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Json, debug_handler};
use regex::Regex;
use robotech::api::Ro;
use robotech::macros::log_call;
use robotech::web::CtrlError;
use robotech::web::ctrl_utils::get_current_user_id;
use sea_orm::DatabaseTransaction;
use std::sync::LazyLock;

/// # 上传文件到指定的存储桶
///
/// 该接口接收一个文件和可选的哈希值，将其上传到指定的存储桶中。
/// 如果提供了哈希值，会与计算出的文件哈希值进行比对，确保文件完整性。
///
/// ## 参数
/// - `bucket`: 路径参数，指定文件上传的目标存储桶名称
/// - `form`: Multipart表单数据，包含上传的文件和其他元数据
///
/// ## 返回值
/// 成功时返回包含文件引用信息的`Ro<OssObjRefVo>`对象
///
/// ## 错误处理
/// - 如果存储桶名称为空，返回验证错误
/// - 如果提供的哈希值与计算出的哈希值不匹配，返回验证错误
#[utoipa::path(
    post,
    path = "/oss/file/upload/{bucket}",
    params(
        ("bucket" = String, Path, description = "存储桶名称")
    ),
    responses((status = OK, body = Ro<OssObjRefVo>))
)]
#[log_call]
#[debug_handler]
pub async fn upload(
    Path(bucket): Path<String>,
    #[skip_log] headers: HeaderMap,
    #[skip_log] multipart: Multipart,
) -> Result<Json<Ro<OssObjRefVo>>, CtrlError> {
    // 从header中解析当前用户ID，如果没有或解析失败则抛出ApiError
    let current_user_id = get_current_user_id(&headers)?;
    // 上传要自己划事务边界（文件 I/O 不能包在事务里），所以这里不传连接
    Ok(Json(
        OssFileSvc::upload(&bucket, multipart, current_user_id).await?,
    ))
}

/// # 下载模式
#[derive(PartialEq)]
enum DownloadMode {
    /// 下载
    Download,
    /// 预览
    Preview,
}

/// # 下载文件
///
/// 该接口根据对象ID下载对应的文件内容。
///
/// ## 参数
/// - `obj_id`: 路径参数，指定要下载的对象ID，格式为数字ID加可选的文件扩展名后缀(如: 12345.jpg)
///
/// ## 返回值
/// 成功时返回文件的二进制内容，以及适当的HTTP头部信息
///
/// ## 错误处理
/// - 如果对象ID格式不正确，返回验证错误
/// - 如果找不到对应的对象，由服务层返回相应错误
#[utoipa::path(
    get,
    path = "/oss/file/download/{obj_id}",
    params(
        ("obj_id" = String, Path, description = "对象ID")
    ),
    responses((status = OK, description = "文件二进制内容", body = Vec<u8>))
)]
#[log_call]
#[debug_handler]
pub async fn download(
    Path(obj_id): Path<String>,
    #[skip_log] headers: HeaderMap,
) -> Result<Response, CtrlError> {
    download_or_preview(DownloadMode::Download, obj_id, headers).await
}

/// # 预览文件
///
/// 该接口根据对象ID预览对应的文件内容，支持Range请求用于视频、音频等大文件的分段加载
///
/// ## 参数
/// - `obj_id`: 路径参数，指定要预览的对象ID，格式为数字ID加可选的文件扩展名后缀(如: 12345.jpg)
/// - `req`: HTTP请求对象，用于检查是否包含Range头以支持部分内容请求
///
/// ## 返回值
/// 成功时根据文件类型返回适当的HTTP响应：
/// - 对于图片、PDF、文本等类型文件，以内联方式返回便于浏览器直接预览
/// - 对于其他类型文件，作为附件下载
/// - 支持HTTP Range请求，实现断点续传和流媒体播放
///
/// ## 错误处理
/// - 如果对象ID格式不正确，返回验证错误
/// - 如果Range头格式不正确，返回验证错误
/// - 如果ID不是有效数字，返回验证错误
/// - 如果找不到对应的对象，由服务层返回相应错误
#[utoipa::path(
    get,
    path = "/oss/file/preview/{obj_id}",
    params(
        ("obj_id" = String, Path, description = "对象ID")
    ),
    responses((status = OK, description = "内联预览内容（支持 Range）", body = Vec<u8>))
)]
#[log_call]
#[debug_handler]
pub async fn preview(
    Path(obj_id): Path<String>,
    #[skip_log] headers: HeaderMap,
) -> Result<Response, CtrlError> {
    download_or_preview(DownloadMode::Preview, obj_id, headers).await
}

#[allow(clippy::result_large_err)]
async fn download_or_preview(
    mode: DownloadMode,
    obj_id: String,
    headers: HeaderMap,
) -> Result<Response, CtrlError> {
    let (obj_id, ext) = parse_obj_id(&obj_id)?;
    let (file_name, ext, file_size, chunk_size, body, start, end) =
        match OssFileSvc::download::<DatabaseTransaction>(headers, obj_id, ext, None).await {
            Ok(value) => value,
            // Range 语法非法或越界：RFC 9110 要求 416 + Content-Range: bytes */size。
            // 框架默认把 Validation 映射成 400，这里按约定 code 单独处理。
            Err(robotech::svc::SvcError::Validation(error))
                if error.code == "range_not_satisfiable" =>
            {
                let size = error
                    .params
                    .get("file_size")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let mut headers = HeaderMap::new();
                headers.insert(
                    header::CONTENT_RANGE,
                    HeaderValue::from_str(&format!("bytes */{size}"))?,
                );
                headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
                return Ok((StatusCode::RANGE_NOT_SATISFIABLE, headers).into_response());
            }
            Err(error) => return Err(error.into()),
        };

    let content_type = if mode == DownloadMode::Download {
        "application/octet-stream"
    } else {
        OssFileSvc::get_content_type_of_preview(&ext).unwrap_or("application/octet-stream")
    };
    let disposition = if content_type == "application/octet-stream" {
        "attachment"
    } else {
        "inline"
    };

    let mut response_headers = HeaderMap::new();
    response_headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes")); // 默认告知客户端本服务器支持 Range 请求
    response_headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    response_headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&content_disposition(disposition, &file_name))?,
    );
    // 浏览器不要按内容猜类型：预览接口的 Content-Type 由扩展名决定，
    // 猜类型会让伪装扩展名的文件按另一个类型执行。
    response_headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // SVG 是可直接执行脚本的文档，必须放进沙箱再 inline，否则构成存储型 XSS。
    if content_type == "image/svg+xml" {
        response_headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("sandbox"),
        );
    }

    let (status_code, content_length) = if let (Some(start_pos), Some(end_pos)) = (start, end) {
        response_headers.insert(
            header::CONTENT_RANGE,
            HeaderValue::from_str(
                format!("bytes {}-{}/{}", start_pos, end_pos, file_size).as_str(),
            )?,
        );
        // 206 的长度是本次区间长度，不是文件总大小；写错会让客户端一直等剩余字节。
        (StatusCode::PARTIAL_CONTENT, chunk_size)
    } else {
        (StatusCode::OK, chunk_size)
    };
    response_headers.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(content_length.to_string().as_str())?,
    );

    Ok((status_code, response_headers, body).into_response())
}

/// # 生成 Content-Disposition 头值
///
/// 文件名可能是中文：`HeaderValue::from_str` 只接受可见 ASCII，直接把中文塞进去
/// 会返回错误并让下载变成 500。这里同时给出 ASCII 回退名和 RFC 5987 的
/// `filename*`（UTF-8 百分号编码），现代浏览器优先用后者。
fn content_disposition(disposition: &str, file_name: &str) -> String {
    let ascii: String = file_name
        .chars()
        .map(|c| match c {
            '"' | '\\' => '_',
            c if c.is_ascii_graphic() || c == ' ' => c,
            _ => '_',
        })
        .collect();
    format!(
        "{disposition}; filename=\"{ascii}\"; filename*=UTF-8''{}",
        percent_encode(file_name)
    )
}

fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(*byte as char);
        } else {
            encoded.push('%');
            encoded.push_str(&format!("{:02X}", *byte));
        }
    }
    encoded
}

/// # 正则表达式，用于匹配对象ID的格式(19位数字+可选的扩展名)
static OBJ_ID_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d+)\.?([a-zA-Z0-9]*)$").unwrap());

/// # 解析对象ID
///
/// 该函数用于解析对象ID，将19位数字和可选的扩展名解析为对象ID和扩展名
///
/// ## 参数
/// - `obj_id`: 对象ID，格式为19位数字和可选的扩展名，如"123456789012345.jpg"
///
/// ## 返回值
/// 返回一个元组，包含对象ID和扩展名。如果对象ID格式不正确，则返回错误
///
/// ## 错误处理
/// - 如果对象ID格式不正确，则返回`ApiError::ValidationError`错误
#[allow(clippy::result_large_err)]
fn parse_obj_id(obj_id: &str) -> Result<(u64, Option<String>), CtrlError> {
    Ok(if let Some(captures) = OBJ_ID_REGEX.captures(obj_id) {
        // 匹配成功，提取19位数字和后缀
        let obj_id = captures.get(1).unwrap().as_str().to_string();
        let obj_id = obj_id
            .parse::<u64>()
            .map_err(|_| validator::ValidationError::new("<id>格式不正确"))?;
        let ext = captures
            .get(2)
            .map(|ext| ext.as_str())
            // 正则第二组可以匹配空串（`123` 会得到 `Some("")`），
            // 空串必须当成「没有扩展名」，否则会和库里的 `ext = None` 判成不相等。
            .filter(|ext| !ext.is_empty())
            .map(str::to_string);

        (obj_id, ext)
    } else {
        Err(validator::ValidationError::new("<id>格式不正确"))?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_obj_id_accepts_plain_and_extension() {
        assert_eq!(parse_obj_id("123").unwrap(), (123, None));
        assert_eq!(
            parse_obj_id("123.jpg").unwrap(),
            (123, Some("jpg".to_string()))
        );
    }

    #[test]
    fn parse_obj_id_rejects_non_numeric() {
        assert!(parse_obj_id("abc").is_err());
        assert!(parse_obj_id("").is_err());
    }

    #[test]
    fn content_disposition_encodes_non_ascii_name() {
        let value = content_disposition("attachment", "报告.pdf");
        // ASCII 回退名只保留可见字符
        assert!(value.contains("filename=\"__.pdf\""), "{value}");
        // RFC 5987 的 UTF-8 百分号编码
        assert!(
            value.contains("filename*=UTF-8''%E6%8A%A5%E5%91%8A.pdf"),
            "{value}"
        );
        // 最终必须能放进 HTTP 头
        assert!(HeaderValue::from_str(&value).is_ok());
    }
}
