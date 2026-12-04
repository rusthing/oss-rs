/*==============================================================*/
/* DBMS name:      MySQL 5.0                                    */
/* Created on:     2026/9/11 16:38:52                           */
/*==============================================================*/


/*==============================================================*/
/* Table: oss_bucket                                            */
/*==============================================================*/
create table oss_bucket
(
   id                   bigint not null  comment 'ID',
   name                 varchar(50) not null  comment '名称
@len 1..=50',
   remark               varchar(50)  comment '备注
@len 0..=50',
   enabled              bit(1) not null default true  comment '启用',
   creater_id           bigint not null  comment '创建者ID',
   create_ms            bigint not null  comment '创建时间戳',
   updater_id           bigint not null  comment '更新者ID',
   update_ms            bigint not null  comment '更新时间戳',
   primary key (id),
   unique key ak_name_oss_bucket (name)
);

alter table oss_bucket comment '桶';

/*==============================================================*/
/* Table: oss_obj                                               */
/*==============================================================*/
create table oss_obj
(
   id                   bigint not null  comment 'ID',
   completed            bit(1) not null default false  comment '是否完成',
   path                 varchar(255) not null  comment '路径
             存储文件的路径',
   size                 bigint  comment '大小',
   hash                 varchar(64)  comment 'Hash
@len 0..=64',
   creater_id           bigint not null  comment '创建者ID',
   create_ms            bigint not null  comment '创建时间戳',
   updater_id           bigint not null  comment '更新者ID',
   update_ms            bigint not null  comment '更新时间戳',
   primary key (id),
   unique key ak_path_oss_obj (path),
   unique key ak_size_and_hash_oss_obj (size, hash)
);

alter table oss_obj comment '对象';

create index idx_oss_obj_create_ms on oss_obj (create_ms);

/*==============================================================*/
/* Table: oss_obj_ref                                           */
/*==============================================================*/
create table oss_obj_ref
(
   id                   bigint not null  comment 'ID',
   obj_id               bigint not null  comment '对象ID',
   bucket_id            bigint not null  comment '桶ID',
   name                 varchar(100) not null  comment '名称(上传时的文件原名，带后缀名)
@len 1..=100',
   ext                  varchar(10)  comment '文件扩展名
@len 0..=10',
   download_url         varchar(200) not null  comment '下载URL
@len 1..=200',
   preview_url          varchar(200)  comment '预览URL
@len 0..=200',
   enabled              bit(1) not null default true  comment '启用',
   creater_id           bigint not null  comment '创建者ID',
   create_ms            bigint not null  comment '创建时间戳',
   updater_id           bigint not null  comment '更新者ID',
   update_ms            bigint not null  comment '更新时间戳',
   primary key (id),
   unique key ak_download_url_oss_obj_ref (download_url)
);

alter table oss_obj_ref comment '对象引用';

alter table oss_obj_ref add constraint fk_obj_id__from__oss_obj foreign key (obj_id)
      references oss_obj (id) on delete restrict on update restrict;

alter table oss_obj_ref add constraint fk_bucket_id__from__oss_bucket foreign key (bucket_id)
      references oss_bucket (id) on delete restrict on update restrict;

