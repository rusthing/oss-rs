//! # 身份透传（不做鉴权）
//!
//! oss-svr 不校验令牌、不判断权限点：登录与授权统一由 gatex 网关负责，服务只关心
//! 「这条请求的操作人是谁」。网关校验通过后把用户 ID 写进 `X-User-Id`，
//! 控制器继续用 `get_current_user_id(&headers)` 读取，业务层不需要改动。
//!
//! ## 两种运行环境
//!
//! * `profile = dev`（`APP_PROFILE=dev`）：本地开发免登录，操作人固定为系统账号 `0`。
//!   客户端带来的 `X-User-Id` 一律被覆盖，避免有人借开发模式冒充任意账号。
//! * 其它环境（缺省 `prod`）：要求请求头带 `X-User-Id`，缺失或不是合法 `u64`
//!   直接返回 401。没有这个头说明请求没经过网关，不能放行。
//!
//! ## 为什么是中间件而不是控制器里逐个校验
//!
//! 写接口（`#[crud]` 生成的 `add`/`modify`/`save`/`upsert`、手写的 `upload`、
//! `del_cascade`）本来就会调 `get_current_user_id`，只在那里校验等于
//! 「未登录也能看全量桶、列表与统计」。这里通过框架的 `ROUTER_LAYER_SLICE`
//! 统一包住全部业务路由，行为才能一致。
//!
//! ## 覆盖范围与放置位置
//!
//! 框架在合并完业务路由之后、合并契约面（`/{service}/openapi.json` 与 `authn` 模式的
//! Swagger UI）与健康检查之前应用这个钩子，因此契约面与健康检查都不会被拦，CORS 预检
//! 也在更外层短路：契约面是产品面，登录要求由网关判，服务侧不认身份。用 `route_layer`
//! 而不是 `layer`：只包已注册路由，未知路径仍是 404。
//!
//! ## 为什么放行下载与预览
//!
//! `/oss/file/download/{obj_id}` 与 `/oss/file/preview/{obj_id}` 是**内容 URL**：
//! 它们被直接塞进 `<img src>`、`<video src>`、`<a download>` 和新标签页，由浏览器
//! 而不是业务前端发起请求。给它们加身份要求，等于要求每一个 `<img>` 都带上身份头 ——
//! 一旦某个页面是匿名打开的（静态站、Unity、报表导出），图片就整批裂开。
//!
//! 这两个接口的凭据是 **`oss_obj_ref.name`（雪花 id，不可枚举）**，不是登录态；
//! 与「列表接口能翻出全量文件名」是两种性质。真要收紧，正确做法是在网关上按
//! 引用名签发短时签名 URL，而不是在这里要求身份头。
//!
//! 其余业务路由（含 `upload`、全部 CRUD、`del_cascade`）一律要求身份。

use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use linkme::distributed_slice;
use robotech::api::Ro;
use robotech::cst::user_id_cst::USER_ID_HEADER_NAME;
use robotech::web::ROUTER_LAYER_SLICE;

/// 内容 URL 前缀：下载与预览按引用名直取文件，不要求登录态（见模块文档）
const CONTENT_PATH_PREFIXES: [&str; 2] = ["/oss/file/download/", "/oss/file/preview/"];

/// # 把身份透传注册为框架级业务路由中间件
///
/// 只在启动合并路由时被调用一次（每个注册项一个函数指针），不涉及请求路径。
#[distributed_slice(ROUTER_LAYER_SLICE)]
static REQUIRE_IDENTITY_LAYER: fn(Router) -> Router = require_identity_layer;

/// 用 `route_layer` 而不是 `layer`：不包 fallback，未匹配路径仍返回 404 而不是 401。
fn require_identity_layer(router: Router) -> Router {
    router.route_layer(axum::middleware::from_fn(require_identity))
}

/// # 身份透传中间件
///
/// 校验/补齐 `X-User-Id` 后交给下游处理器；失败时返回 401 + `Ro.result = -2`。
pub async fn require_identity(mut request: Request, next: Next) -> Response {
    // 内容 URL 直接放行：见模块文档「为什么放行下载与预览」
    if is_content_path(request.uri().path()) {
        return next.run(request).await;
    }

    match identity_header(request.headers(), crate::config::is_dev_profile()) {
        Ok(value) => {
            request.headers_mut().insert(USER_ID_HEADER_NAME, value);
            next.run(request).await
        }
        Err(detail) => unauthorized(&detail),
    }
}

/// 是否内容 URL（下载 / 预览）
fn is_content_path(path: &str) -> bool {
    CONTENT_PATH_PREFIXES
        .iter()
        .any(|prefix| path.starts_with(prefix))
}

/// # 解析当前请求的操作人
///
/// ## 参数
/// * `headers` - 原始请求头
/// * `dev` - 是否开发环境（免登录）
///
/// ## 返回值
/// * `Ok(HeaderValue)` - 要写回请求头的用户 ID
/// * `Err(String)` - 拒绝原因（写进 `Ro.detail`）
fn identity_header(headers: &HeaderMap, dev: bool) -> Result<HeaderValue, String> {
    if dev {
        return Ok(HeaderValue::from_static("0"));
    }

    let value = headers
        .get(USER_ID_HEADER_NAME)
        .ok_or_else(|| format!("请求头缺少 {USER_ID_HEADER_NAME}：oss 只接受网关注入的身份"))?;
    let text = value
        .to_str()
        .map_err(|_| format!("请求头 {USER_ID_HEADER_NAME} 不是合法的 ASCII 文本"))?;
    // 只做形状校验：真正解析用户还会由 `get_current_user_id()` 再做一次，
    // 这里提前拦是为了让读取类接口也能在身份缺失时统一 401。
    //
    // 控制器侧的 `get_current_user_id()` 直接 `parse()`、不会 trim。若这里放行
    // 却原样写回带空白的头（如 " 123"），中间件过了、控制器却 400。因此解析时
    // trim、写回也必须是 trim 后的规范化值，两处口径一致。
    let user_id = text
        .trim()
        .parse::<u64>()
        .map_err(|_| format!("请求头 {USER_ID_HEADER_NAME} 应为 u64，实际收到 {text:?}"))?;

    Ok(HeaderValue::from_str(user_id.to_string().as_str())
        .map_err(|_| format!("请求头 {USER_ID_HEADER_NAME} 无法规范化为数字"))?)
}

/// 统一 401 响应
fn unauthorized(detail: &str) -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(Ro::<()>::warn("未登录或身份缺失".to_string()).detail(Some(detail.to_string()))),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(user_id: Option<&str>) -> HeaderMap {
        let mut map = HeaderMap::new();
        if let Some(user_id) = user_id {
            map.insert(
                USER_ID_HEADER_NAME,
                HeaderValue::from_str(user_id).expect("header"),
            );
        }
        map
    }

    #[test]
    fn dev_overrides_client_supplied_identity() {
        let value = identity_header(&headers(Some("12345")), true).unwrap();
        assert_eq!(value, "0");
        assert_eq!(identity_header(&HeaderMap::new(), true).unwrap(), "0");
    }

    #[test]
    fn prod_requires_identity_header() {
        let error = identity_header(&HeaderMap::new(), false).unwrap_err();
        assert!(error.contains(USER_ID_HEADER_NAME), "{error}");
    }

    #[test]
    fn prod_passes_through_gateway_identity() {
        assert_eq!(
            identity_header(&headers(Some("10086")), false).unwrap(),
            "10086"
        );
    }

    #[test]
    fn prod_rejects_malformed_identity() {
        assert!(identity_header(&headers(Some("abc")), false).is_err());
        assert!(identity_header(&headers(Some("")), false).is_err());
    }

    #[test]
    fn content_paths_are_anonymous() {
        assert!(is_content_path("/oss/file/download/123456789.jpg"));
        assert!(is_content_path("/oss/file/preview/123456789"));
        // 上传、CRUD、级联删除都不在放行名单里
        assert!(!is_content_path("/oss/file/upload/avatar"));
        assert!(!is_content_path("/oss/obj/list"));
        assert!(!is_content_path("/oss/bucket/cascade/1"));
    }

    /// 打一次真实请求：证明中间件确实挂上了，而不是只有纯函数对
    fn app() -> Router {
        Router::new()
            .route("/oss/obj/list", axum::routing::get(|| async { "ok" }))
            .route(
                "/oss/file/preview/{obj_id}",
                axum::routing::get(|| async { "ok" }),
            )
            .route_layer(axum::middleware::from_fn(require_identity))
    }

    fn request(uri: &str, user_id: Option<&str>) -> Request<axum::body::Body> {
        let builder = Request::get(uri);
        match user_id {
            Some(user_id) => builder
                .header(USER_ID_HEADER_NAME, user_id)
                .body(axum::body::Body::empty())
                .expect("request"),
            None => builder.body(axum::body::Body::empty()).expect("request"),
        }
    }

    #[tokio::test]
    async fn router_gates_business_routes_but_not_content_urls() {
        use tower::ServiceExt;

        crate::config::set_app_profile(Some("prod"));
        // 业务路由：没有身份头 → 401
        let response = app().oneshot(request("/oss/obj/list", None)).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        // 业务路由：带身份头 → 放行
        let response = app()
            .oneshot(request("/oss/obj/list", Some("7")))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        // 内容 URL：没有身份头也放行（<img> / <video> 直接取的地址）
        let response = app()
            .oneshot(request("/oss/file/preview/123456789", None))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        // 复位：这个静态量是进程级共享的，留着 dev 会影响同进程里后续的测试
        crate::config::set_app_profile(None);
    }
}
