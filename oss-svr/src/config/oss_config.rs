use arc_swap::ArcSwapOption;
use bytesize::ByteSize;
use config::Value;
use robotech::cfg::CfgError;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tracing::{info, warn};
use wheel_rs::config_utils::has_config_changed;

const OSS_CONFIG_KEY: &str = "oss";
static OSS_CONFIG: ArcSwapOption<OssConfig> = ArcSwapOption::const_empty();

pub fn get_oss_config() -> Result<Arc<OssConfig>, CfgError> {
    OSS_CONFIG
        .load_full()
        .ok_or(CfgError::NotInit("OSS config not initialized".to_string()))
}

pub fn set_oss_config(config: &OssConfig) {
    OSS_CONFIG.store(Some(Arc::new(config.clone())));
}

pub fn setup_oss_config(mut oss_config: OssConfig, changed: &Option<HashMap<String, Value>>) {
    // 缓冲区为 0 会让读写循环原地打转：上传侧 `chunk_end = chunk_start + 0`
    // 永远不前进（死循环、请求挂死），下载侧 `ReaderStream::with_capacity(_, 0)`
    // 直接产出空 body 却仍按文件总长写 Content-Length。两者都会把客户端挂住，
    // 所以在配置入口就纠正为默认值，而不是散落在各个使用点 defensively clamp。
    if oss_config.upload_buffer_size.as_u64() == 0 {
        warn!("[oss] upload-buffer-size 为 0，已纠正为默认值 {}", upload_buffer_size_default());
        oss_config.upload_buffer_size = upload_buffer_size_default();
    }
    if oss_config.download_buffer_size.as_u64() == 0 {
        warn!("[oss] download-buffer-size 为 0，已纠正为默认值 {}", download_buffer_size_default());
        oss_config.download_buffer_size = download_buffer_size_default();
    }
    info!("setup oss config...: {oss_config:?}");
    if changed
        .as_ref()
        .map(|changed| has_config_changed(OSS_CONFIG_KEY, changed))
        .unwrap_or(true)
    {
        set_oss_config(&oss_config);
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "kebab-case")]
pub struct OssConfig {
    /// 文件根目录
    #[serde(default = "file_root_dir_default")]
    pub file_root_dir: String,
    /// 存储文件目录格式
    #[serde(default = "file_dir_format_default")]
    pub file_dir_format: String,
    /// 上传文件限制的大小
    #[serde(default = "upload_file_limit_size_default")]
    pub upload_file_limit_size: ByteSize,
    /// 上传缓冲区大小
    #[serde(default = "upload_buffer_size_default")]
    pub upload_buffer_size: ByteSize,
    /// 下载缓冲区大小
    #[serde(default = "download_buffer_size_default")]
    pub download_buffer_size: ByteSize,
}

impl Default for OssConfig {
    fn default() -> Self {
        OssConfig {
            file_root_dir: file_root_dir_default(),
            file_dir_format: file_dir_format_default(),
            upload_file_limit_size: upload_file_limit_size_default(),
            upload_buffer_size: upload_buffer_size_default(),
            download_buffer_size: download_buffer_size_default(),
        }
    }
}

fn file_root_dir_default() -> String {
    "storage".to_string()
}

fn file_dir_format_default() -> String {
    "%Y/%m/%d/%H".to_string()
}

fn upload_file_limit_size_default() -> ByteSize {
    ByteSize::mib(300)
}
fn upload_buffer_size_default() -> ByteSize {
    ByteSize::mib(1)
}

fn download_buffer_size_default() -> ByteSize {
    ByteSize::mib(1)
}

fn default_true() -> bool {
    true
}

fn default_clean_job_name() -> String {
    "OSS 孤儿对象清理".to_string()
}

fn default_clean_job_executor() -> String {
    // 执行器编码是 jobx 侧 Stream 的路由键，改它等于让所有旧计划分派到没人订阅的 Stream。
    // 一个执行器编码只能绑一个处理器，oss 只有这一个计划，不会撞。
    "oss.orphan-clean".to_string()
}

fn default_clean_job_interval() -> String {
    "1h".to_string()
}

fn default_clean_job_group() -> String {
    "OSS".to_string()
}

fn default_clean_job_expire() -> String {
    "1h".to_string()
}

fn default_clean_job_batch_size() -> u32 {
    500
}

fn default_clean_job_min_age() -> String {
    "10m".to_string()
}

/// # 孤儿对象清理计划
///
/// **默认就有**，不需要写进配置：
///
/// | 项 | 默认值 |
/// |----|--------|
/// | `enabled` | `true` |
/// | `name` | `OSS 孤儿对象清理` |
/// | `executor-code` | `oss.orphan-clean` |
/// | `interval-duration` | `1h` |
/// | `group-name` | `OSS` |
/// | `task-expire-duration` | `1h` |
/// | `batch-size` | `500` |
/// | `min-age-duration` | `10m` |
///
/// ## 为什么需要它
///
/// `oss_obj` 里有两种「没有引用的行」，都只增不减：
///
/// 1. **去重竞态**：两个副本同时上传同一份内容时都查不到对方，各自落盘；后完成的那一个
///    发现对象已存在，删掉自己的文件、把引用改指向对方，**它自己那行 `oss_obj` 就再也没人引用**；
/// 2. **唯一 `(size, hash)` 约束的输家**：同一时刻两条 `completed = true` 的回写撞约束，
///    失败那条的对象行留下来。
///
/// 这些行的文件已经删了或不属于它，占的是行数与扫描窗口，不清就一直涨。
///
/// ## 为什么必须有 `min-age-duration`
///
/// 正常上传是「对象行 + 引用行同一个事务」，未提交的行对清理任务不可见，所以出生即引用。
/// 但这是**当前实现**的时序，不是接口契约：任何一处把两步拆开（或被人工 `POST /oss/obj/add`
/// 建档后再建引用）都会造出一个短暂无引用的对象。没有宽限期时，清理任务恰好插在中间那一拍
/// 就会把正在上传的文件删掉——文件服务删错文件是不可逆的。10 分钟宽限把这类窗口压成
/// 「只清历史垃圾」，代价只是垃圾多留一会儿。
///
/// ## 清理口径
///
/// 每轮按 `batch-size` 分批删，一次只处理一页：首次启用时可能积压大量历史行，
/// 一口气删完会长时间持锁、把 WAL 打爆。
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "kebab-case")]
pub struct OssCleanJobConfig {
    /// 是否注册。默认开；显式 `enabled = false` 可关掉（本地不想连 jobx 时用）
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 计划名称。同名视为同一个计划，重复启动撞唯一键后只补分组
    #[serde(default = "default_clean_job_name")]
    pub name: String,
    /// 执行器编码。**必须与执行器配置一致**，否则计划照常分派、没有执行器认领
    #[serde(default = "default_clean_job_executor")]
    pub executor_code: String,
    /// 清理周期
    #[serde(default = "default_clean_job_interval")]
    pub interval_duration: String,
    /// jobx 计划分组名（给人看的归类维度，不存在会自动创建）
    #[serde(default = "default_clean_job_group")]
    pub group_name: String,
    /// 任务记录保留时长
    #[serde(default = "default_clean_job_expire")]
    pub task_expire_duration: String,
    /// 单轮最多删多少行
    #[serde(default = "default_clean_job_batch_size")]
    pub batch_size: u32,
    /// 宽限期：只清 `create_ms` 早于「现在 - 这个值」的对象行
    #[serde(default = "default_clean_job_min_age")]
    pub min_age_duration: String,
    /// 备注，只在该计划首次创建时写入
    #[serde(default)]
    pub remark: Option<String>,
}

impl Default for OssCleanJobConfig {
    fn default() -> Self {
        OssCleanJobConfig {
            enabled: default_true(),
            name: default_clean_job_name(),
            executor_code: default_clean_job_executor(),
            interval_duration: default_clean_job_interval(),
            group_name: default_clean_job_group(),
            task_expire_duration: default_clean_job_expire(),
            batch_size: default_clean_job_batch_size(),
            min_age_duration: default_clean_job_min_age(),
            remark: None,
        }
    }
}
