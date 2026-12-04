/*==============================================================*/
/* DBMS name:      MySQL 5.0                                    */
/* Created on:     2026/9/9 10:29:12                            */
/*==============================================================*/
/* 本脚本已按 pgsql 侧全部迁移（截至 20261203213000）收敛，与
   model/create-table-pgsql.sql 及 oss-api 的 MO 实体保持一致：
   - 审计列 creater_id / updater_id，时间戳 create_ms / update_ms
   - oss_obj.completed（默认 false），size / hash 可空
   - oss_obj_ref.download_url / preview_url，enabled
   - 唯一约束名按框架约定 ak_{列}_{表}（小写），便于 dao_error 回查中文提示
   - 外键名与 pgsql 一致：fk_obj_id__from__oss_obj / fk_bucket_id__from__oss_bucket
   - idx_oss_obj_create_ms：孤儿清理按 create_ms 分页扫描
   注意：MySQL 用 TINYINT(1) 表示布尔；sqlx 迁移在事务内执行，
   不能用 CREATE INDEX CONCURRENTLY（MySQL 本身也不支持该语法）。
   ============================================================== */

/*==============================================================*/
/* Table: oss_bucket                                            */
/*==============================================================*/
create table oss_bucket
(
    id                   bigint       not null comment 'ID',
    name                 varchar(50)  not null comment '名称',
    remark               varchar(50)  null     comment '备注',
    enabled              tinyint(1)   not null default 1 comment '启用',
    creater_id           bigint       not null comment '创建者ID',
    create_ms            bigint       not null comment '创建时间戳',
    updater_id           bigint       not null comment '更新者ID',
    update_ms            bigint       not null comment '更新时间戳',
    primary key (id),
    constraint ak_name_oss_bucket unique (name)
);

alter table oss_bucket comment '桶';

/*==============================================================*/
/* Table: oss_obj                                               */
/*==============================================================*/
create table oss_obj
(
    id                   bigint       not null comment 'ID',
    completed            tinyint(1)   not null default 0 comment '是否完成',
    path                 varchar(255) not null comment '路径 存储文件的路径',
    size                 bigint       null     comment '大小',
    hash                 varchar(64)  null     comment 'Hash',
    creater_id           bigint       not null comment '创建者ID',
    create_ms            bigint       not null comment '创建时间戳',
    updater_id           bigint       not null comment '更新者ID',
    update_ms            bigint       not null comment '更新时间戳',
    primary key (id),
    constraint ak_path_oss_obj unique (path),
    constraint ak_size_and_hash_oss_obj unique (size, hash)
);

alter table oss_obj comment '对象';

-- 孤儿清理（wkr/orphan_wkr.rs）按 create_ms 分页扫描，必须建索引
create index idx_oss_obj_create_ms on oss_obj (create_ms);

/*==============================================================*/
/* Table: oss_obj_ref                                           */
/*==============================================================*/
create table oss_obj_ref
(
    id                   bigint       not null comment '对象引用ID',
    obj_id               bigint       not null comment '对象ID',
    bucket_id            bigint       not null comment '桶ID',
    name                 varchar(100) not null comment '名称(上传时的文件原名，带后缀名)',
    ext                  varchar(10)  null     comment '文件扩展名',
    download_url         varchar(200) not null comment '下载URL',
    preview_url          varchar(200) null     comment '预览URL',
    enabled              tinyint(1)   not null default 1 comment '启用',
    creater_id           bigint       not null comment '创建者ID',
    create_ms            bigint       not null comment '创建时间戳',
    updater_id           bigint       not null comment '更新者ID',
    update_ms            bigint       not null comment '更新时间戳',
    primary key (id),
    constraint ak_download_url_oss_obj_ref unique (download_url)
);

alter table oss_obj_ref comment '对象引用';

alter table oss_obj_ref add constraint fk_obj_id__from__oss_obj foreign key (obj_id)
    references oss_obj (id) on delete restrict on update restrict;

alter table oss_obj_ref add constraint fk_bucket_id__from__oss_bucket foreign key (bucket_id)
    references oss_bucket (id) on delete restrict on update restrict;
