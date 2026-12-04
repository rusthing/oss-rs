use crate::mo::oss_obj_ref::{Column as OssObjRefColumn, Entity as OssObjRefEntity};
use robotech::macros::dao;
use sea_orm::{ColumnTrait, QueryOrder, QuerySelect, QueryTrait};

#[dao(
    unique_keys: [
        ("path", "对象路径"),
        ("size,hash", "对象大小与Hash"),
    ],
    like_columns: [
        Column::Path,
        Column::Hash,
    ],
)]
pub struct OssObjDao;

impl OssObjDao {
    /// # 获取孤立没有关联对象引用的记录
    ///
    /// 此函数负责获取那些在 `oss_obj_ref` 表中没有关联记录的 `oss_obj` 记录。
    /// 这有助于清理孤立的数据，释放存储空间。
    ///
    /// ## 参数
    /// * `db` - 数据库连接 trait 对象
    ///
    /// ## 返回值
    /// 返回查询到的记录列表
    ///
    /// ## 为什么只取 `completed = true`
    ///
    /// `completed = false` 的占位行代表上传可能仍在进行（已提交占位行、字节流还在写、
    /// 引用还没建）。手工触发全量清理若把它当成孤儿删掉，就会 unlink 正在写的文件 ——
    /// 文件服务删错不可逆。失败留下的占位行由上传路径当场收尾，不在这里兜底。
    #[allow(clippy::result_large_err)]
    pub async fn find_orphaned<C>(db: &C) -> Result<Vec<Model>, DaoError>
    where
        C: ConnectionTrait,
    {
        // 使用子查询删除没有关联记录的oss_obj记录
        Entity::find()
            .filter(
                Column::Id.not_in_subquery(
                    OssObjRefEntity::find()
                        .select_only()
                        .column(OssObjRefColumn::ObjId)
                        .into_query(),
                ),
            )
            .filter(Column::Completed.eq(true))
            .all(db)
            .await
            .map_err(DaoError::parse_db_err)
    }

    /// # 分批获取「足够旧」的孤立记录
    ///
    /// 与 [`Self::find_orphaned`] 的区别有两处，都是给周期清理用的：
    ///
    /// * **只取 `completed = true` 的行**：这是关键。`completed = false` 的占位行代表
    ///   上传可能仍在进行 —— 占位行已提交、字节流还在写、引用还没建。宽限期
    ///   `create_ms < create_ms_before` 盖不住一个超过宽限时长的大文件上传，
    ///   一旦命中就会把正在写的文件 unlink 掉，文件服务删错不可逆。
    ///   上传失败留下的 `completed = false` 占位行由 `store_uploaded_file` 的错误收尾
    ///   当场删除（见 oss_file_svc.rs），不需要周期任务来碰在传状态。
    /// * **只取 `create_ms < create_ms_before` 的行**：completed=true 却无引用，说明是
    ///   去重竞态的输家或唯一约束冲突的残留，文件已删或已归别人，再留宽限只是为了不
    ///   撞「刚提交还没建引用」的极短窗口。
    /// * **带上 `limit`**。首次启用时可能积压大量历史行，一次只取一页，避免长事务与巨大结果集。
    ///
    /// ## 参数
    /// * `create_ms_before` - 只取创建时间早于该毫秒时间戳的行（宽限期右边界）
    /// * `limit` - 单轮最多取多少行
    /// * `db` - 数据库连接
    ///
    /// ## 返回值
    /// 按 `create_ms` 升序返回的一页孤立记录（先清最老的）
    #[allow(clippy::result_large_err)]
    pub async fn find_orphaned_before<C>(
        create_ms_before: i64,
        limit: u64,
        db: &C,
    ) -> Result<Vec<Model>, DaoError>
    where
        C: ConnectionTrait,
    {
        Entity::find()
            .filter(
                Column::Id.not_in_subquery(
                    OssObjRefEntity::find()
                        .select_only()
                        .column(OssObjRefColumn::ObjId)
                        .into_query(),
                ),
            )
            .filter(Column::CreateMs.lt(create_ms_before))
            .filter(Column::Completed.eq(true))
            .order_by_asc(Column::CreateMs)
            .limit(limit)
            .all(db)
            .await
            .map_err(DaoError::parse_db_err)
    }
}
