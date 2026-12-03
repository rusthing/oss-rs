use crate::config::oss_config::{OssCleanJobConfig, OssConfig};
use arc_swap::ArcSwapOption;
use idworker::IdWorkerConfig;
use robotech::db::DbConnConfig;
use robotech::redis::RedisConfig;
use robotech::web::WebServerConfig;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;

/// 未显式声明运行环境时按 `prod` 处理：没有配置就按最严格的口径跑。
pub const DEFAULT_PROFILE: &str = "prod";

/// 受支持的运行环境。
///
/// 写错（`APP_PROFILE=deve`）时不能静默落回 prod 或悄悄当成 dev ——
/// 前者会让本地开发莫名要求登录，后者更危险：拼错一个字母就把免登录打开了。
pub const ALLOWED_PROFILES: [&str; 3] = ["dev", "test", "prod"];

/// 运行环境在进程内的缓存（配置热更新时整体替换）
static APP_PROFILE: ArcSwapOption<String> = ArcSwapOption::const_empty();

/// # 缓存运行环境
///
/// 由 `main` 在启动/热更新时调用；未初始化时按 [`DEFAULT_PROFILE`] 处理。
pub fn set_app_profile(profile: Option<&str>) {
    APP_PROFILE.store(Some(Arc::new(
        profile.unwrap_or(DEFAULT_PROFILE).trim().to_string(),
    )));
}

/// # 当前运行环境
pub fn profile_name() -> String {
    APP_PROFILE
        .load_full()
        .map(|profile| (*profile).clone())
        .unwrap_or_else(|| DEFAULT_PROFILE.to_string())
}

/// # 当前是否开发环境
///
/// 只有 `profile = dev` 才免登录；鉴权中间件与启动校验共用这一判定。
///
/// 走 `load()` 的守卫直接比对，不经过 [`profile_name`] 的 `String` 分配：
/// 这个函数在中间件里**每个请求**都要调一次，只有热更新那一刻才需要真拷贝。
pub fn is_dev_profile() -> bool {
    APP_PROFILE
        .load()
        .as_deref()
        .map(String::as_str)
        .unwrap_or(DEFAULT_PROFILE)
        == "dev"
}

/// 配置文件结构
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "kebab-case")]
pub struct AppConfig {
    /// 运行环境（dev / test / prod）
    ///
    /// 由配置文件根节点的 `profile` 读取，也可以用环境变量 `APP_PROFILE` 覆盖。
    /// 缺省视为 `prod`：没有显式声明环境时按最严格的口径处理。
    /// 只有 `dev` 免登录（操作人固定为 `user_id = 0`），其它环境要求网关注入 `X-User-Id`。
    #[serde(default)]
    pub profile: Option<String>,
    /// oss
    #[serde(default = "OssConfig::default")]
    pub oss: OssConfig,
    /// 孤儿对象清理计划。**默认就注册**：去重竞态与失败路径都会留下没有引用的
    /// `oss_obj` 行，不清理就只增不减，见 [`OssCleanJobConfig`]。
    #[serde(default)]
    pub oss_clean_job: OssCleanJobConfig,
    /// db
    pub db: DbConnConfig,
    /// Web服务器
    #[serde(default = "WebServerConfig::default")]
    pub web: WebServerConfig,
    /// id_worker
    #[serde(default = "IdWorkerConfig::default")]
    pub id_worker: IdWorkerConfig,
    /// API 客户端表（键是逻辑名，如 `jobx`）。孤儿对象清理向 jobx 注册计划时用；
    /// 没配时跳过注册，手工调 `POST /oss/obj/delete-orphaned` 仍可用。
    #[serde(default)]
    pub api: HashMap<String, robotech::api_client::ApiClientConfig>,
    /// Redis。jobx 执行器从 Stream 收任务；没配时跳过注册。
    #[serde(default)]
    pub redis: Option<RedisConfig>,
}

impl AppConfig {
    /// 运行环境名；没有配置 profile 时按 `prod` 处理。
    pub fn profile_name(&self) -> &str {
        self.profile
            .as_deref()
            .map(str::trim)
            .filter(|profile| !profile.is_empty())
            .unwrap_or(DEFAULT_PROFILE)
    }

    /// 是否开发环境。
    pub fn is_dev(&self) -> bool {
        self.profile_name() == "dev"
    }
}

/// # 启动期校验
///
/// 鉴权由网关负责，oss 只做「身份透传」，所以这里不校验令牌相关配置，
/// 只保证运行环境本身是受支持的值：拼错 profile 会让免登录判定走向不可预期的分支。
///
/// 必须在监听端口前调用，配置不合法时让进程直接起不来。
pub fn validate_app_config(config: &AppConfig) -> Result<(), String> {
    let profile = config.profile_name();
    if !ALLOWED_PROFILES.contains(&profile) {
        return Err(format!(
            "profile={profile} 不是受支持的运行环境（{}）：应通过 APP_PROFILE 指定",
            ALLOWED_PROFILES.join(" / ")
        ));
    }
    if config.is_dev() {
        tracing::warn!(
            "profile=dev：oss 不做登录校验，所有请求的操作人固定为 user_id=0，禁止用于生产"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 用真实的反序列化路径构造 `AppConfig`：`db` 是唯一必填段，
    /// 其余都靠 `#[serde(default)]`。这样连「缺 profile 能不能解析成功」一起验证了。
    ///
    /// `extra` 必须排在 `[db]` **之前** —— TOML 里键属于它上面最近的表头，
    /// 追加到 `[db]` 后面会变成 `db.profile`（被 serde 静默忽略，测出来的全是假绿）。
    fn parse(extra: &str) -> AppConfig {
        let toml = format!("{extra}[db]\nurl = \"postgres://localhost/oss\"\n");
        config::Config::builder()
            .add_source(config::File::from_str(&toml, config::FileFormat::Toml))
            .build()
            .expect("build config")
            .try_deserialize()
            .expect("deserialize AppConfig")
    }

    /// 没有配置 `profile` 时必须按 **prod** 处理。
    ///
    /// 这条是安全契约：`oss-svr.toml` 里**故意不写** `profile`，本地开发靠
    /// `APP_PROFILE=dev`；一旦默认值被改成 dev，仓库里那份配置文件就等于
    /// 「所有镜像默认免登录」，而镜像里那句注释没人会去看。
    #[test]
    fn missing_profile_defaults_to_prod_not_dev() {
        let config = parse("");
        assert_eq!(config.profile, None);
        assert_eq!(config.profile_name(), "prod");
        assert!(!config.is_dev());
        assert!(validate_app_config(&config).is_ok());
    }

    /// 空白串等同没配（`profile = ""` / `profile = "  "`），不能算成 dev
    #[test]
    fn blank_profile_is_treated_as_missing() {
        for blank in ["", " ", "   "] {
            let config = parse(&format!("profile = \"{blank}\"\n"));
            assert_eq!(config.profile_name(), "prod", "profile={blank:?}");
            assert!(!config.is_dev(), "profile={blank:?}");
        }
    }

    /// 拼错的环境名必须在启动期就失败：静默落回 prod 会让本地开发莫名 401，
    /// 静默当成 dev 更糟 —— 一个字母的错字就打开了免登录。
    #[test]
    fn unknown_profile_is_rejected() {
        for wrong in ["deve", "DEV", "production", "dev strict"] {
            let config = parse(&format!("profile = \"{wrong}\"\n"));
            assert!(validate_app_config(&config).is_err(), "profile={wrong:?}");
        }
    }

    /// 进程内缓存（中间件读它）与配置（启动校验读它）必须同口径
    #[test]
    fn cached_profile_matches_config() {
        set_app_profile(Some("dev"));
        assert_eq!(profile_name(), "dev");
        assert!(is_dev_profile());

        // 复位到缺省，验证「没初始化 = prod」
        set_app_profile(None);
        assert_eq!(profile_name(), DEFAULT_PROFILE);
        assert!(!is_dev_profile());
    }

    /// 孤儿清理的默认值要能跑：默认开启、宽限期足够覆盖一次上传、过期时间大于间隔
    #[test]
    fn orphan_clean_job_defaults_are_sane() {
        let config = parse("");
        let job = &config.oss_clean_job;
        assert!(job.enabled);
        assert!(job.batch_size >= 1);
        assert!(!job.executor_code.is_empty());
        // interval < 60s 时框架要求必须配 task_expire_duration，这里默认值就该满足
        assert!(!job.interval_duration.is_empty());
        assert!(!job.task_expire_duration.is_empty());
        assert!(!job.min_age_duration.is_empty());
    }
}
