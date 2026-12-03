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
            .all(db)
            .await
            .map_err(DaoError::parse_db_err)
    }

    /// # 分批获取「足够旧」的孤立记录
    ///
    /// 与 [`Self::find_orphaned`] 的区别有两处，都是给周期清理用的：
    ///
    /// * **只取 `create_ms < create_ms_before` 的行**。上传的时序是「短事务插占位行 →
    ///   无事务落盘 → 短事务置完成并建引用」，中间确实存在一段**已提交、还没有引用**
    ///   的窗口，长度取决于上传耗时（几百 MiB 可能是分钟级）。宽限期必须盖住这个窗口，
    ///   否则会把正在上传的文件删掉 —— 文件服务删错文件不可逆。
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
            .order_by_asc(Column::CreateMs)
            .limit(limit)
            .all(db)
            .await
            .map_err(DaoError::parse_db_err)
    }
}
