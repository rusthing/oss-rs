use crate::mo::{oss_bucket, oss_obj};
use robotech::macros::dao;
use sea_orm::ColumnTrait;

/// 对象引用
///
/// ## 唯一约束
/// - `download_url`：同一份下载地址只留一条引用。约束名 `ak_download_url_oss_obj_ref`，
///   按框架的 `ak_{列名_and_连接}_{表名}` 生成，重复引用能回查到中文提示。
/// - `url`：旧约束名 `ak_url_oss_obj_ref` 的别名。这个 Key 的 code 原本是 `URL`
///   （约束其实建在 `download_url` 上），改名见
///   `migrations/pgsql/20261023193918_alter-table.sql`；还没跑到这条迁移的库，
///   PostgreSQL 报出来的仍是旧名，留住这条别名才不会退化成 500。
#[dao(
    unique_keys: [
        ("download_url", "对象引用的下载URL"),
        ("url", "对象引用的下载URL")
    ],
    foreign_keys: [
        ("bucket_id", "oss_bucket", "桶"),
        ("obj_id", "oss_obj", "对象")
    ],
    like_columns: [
        Column::Name,
        Column::DownloadUrl,
        Column::PreviewUrl
    ],
    related_table: [
        "oss_bucket",
        "oss_obj"
    ]
)]
pub struct OssObjRefDao;

impl OssObjRefDao {
    /// # 统计指向某个对象的引用条数
    ///
    /// 删除对象前的「还有没有别人在用」判定必须走 count，不能依赖删除时撞外键：
    /// PostgreSQL 里外键冲突会让整个事务进入 aborted 状态，后续语句全部失败，
    /// 连回滚前的响应也不可信。用 count 精确判断，才能把「被引用」与真实错误分开。
    ///
    /// ## 参数
    /// * `obj_id` - 物理对象 ID
    /// * `db` - 数据库连接 / 事务
    ///
    /// ## 返回值
    /// 引用条数；查询失败返回 `DaoError`
    #[allow(clippy::result_large_err)]
    pub async fn count_by_obj_id<C>(obj_id: U64, db: &C) -> Result<U64, DaoError>
    where
        C: ConnectionTrait,
    {
        Entity::find()
            .filter(Column::ObjId.eq(obj_id.0 as i64))
            .count(db)
            .await
            .map(|n| U64::from(n))
            .map_err(DaoError::parse_db_err)
    }

    /// # 列出某桶下所有引用指向的对象 ID（去重）
    ///
    /// 级联删除先收集这些 ID，删完引用与桶行、事务提交后再逐个判断是否已成为孤儿。
    /// 只在事务内读，保证「收集到的候选」与「删掉的引用」是同一份快照。
    ///
    /// ## 参数
    /// * `bucket_id` - 存储桶 ID
    /// * `db` - 数据库连接 / 事务
    ///
    /// ## 返回值
    /// 去重后的对象 ID 列表；查询失败返回 `DaoError`
    #[allow(clippy::result_large_err)]
    pub async fn list_obj_ids_by_bucket<C>(bucket_id: U64, db: &C) -> Result<Vec<U64>, DaoError>
    where
        C: ConnectionTrait,
    {
        let models = Entity::find()
            .filter(Column::BucketId.eq(bucket_id.0 as i64))
            .all(db)
            .await
            .map_err(DaoError::parse_db_err)?;
        // 去重：同一份内容被同桶多条引用时，obj_id 会重复出现
        let mut ids = Vec::new();
        for model in models {
            let id = U64::from(model.obj_id);
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        Ok(ids)
    }
}
