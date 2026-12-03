//! # DTO 校验标签的回归测试
//!
//! 列注释是 DTO 校验的唯一来源：`@len` 写错、列宽改了忘了同步注释，
//! 生产上表现为「接口能收下超长值，写库时才炸」。这些用例跟着模型注释走，
//! 改注释或改 DDL 时应该先红。
//!
//! `#[crud_dto]` 给每个字段生成的都是 `Option<T>`（必填由 `required` 规则表达，
//! 不是靠类型），可空列再包一层 `Option`；`None` 表示「这次请求没传这个字段」。

#![cfg(all(test, feature = "server"))]

use robotech::api::U64;
use validator::Validate;

use crate::dto::oss_bucket_dto::*;
use crate::dto::oss_obj_dto::*;
use crate::dto::oss_obj_ref_dto::*;

#[test]
fn bucket_name_matches_len_1_to_50() {
    // oss_bucket.name 注释为 `@len 1..=50`
    assert!(
        OssBucketAddDto {
            name: Some("a".repeat(50)),
            ..Default::default()
        }
        .validate()
        .is_ok()
    );
    assert!(
        OssBucketAddDto {
            name: Some("a".repeat(51)),
            ..Default::default()
        }
        .validate()
        .is_err(),
        "超过 50 个字符应当被拒绝"
    );
    assert!(
        OssBucketAddDto {
            name: Some(String::new()),
            ..Default::default()
        }
        .validate()
        .is_err(),
        "空名称应当被拒绝"
    );
    assert!(
        OssBucketAddDto {
            name: None,
            ..Default::default()
        }
        .validate()
        .is_err(),
        "非空列缺失应当报必填"
    );
}

#[test]
fn bucket_remark_matches_len_0_to_50() {
    // oss_bucket.remark 注释为 `@len 0..=50`，可空
    assert!(
        OssBucketAddDto {
            name: Some("bucket".to_string()),
            remark: Some(Some(String::new())),
            ..Default::default()
        }
        .validate()
        .is_ok()
    );
    assert!(
        OssBucketAddDto {
            name: Some("bucket".to_string()),
            remark: Some(Some("a".repeat(51))),
            ..Default::default()
        }
        .validate()
        .is_err()
    );
}

#[test]
fn obj_path_and_hash_match_model_comments() {
    // oss_obj.path: `@len 1..=255`；hash: `@len 0..=64`
    let valid = || OssObjAddDto {
        path: Some("/storage/a".to_string()),
        ..Default::default()
    };
    assert!(valid().validate().is_ok());
    assert!(
        OssObjAddDto {
            path: Some("a".repeat(256)),
            ..Default::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        OssObjAddDto {
            path: None,
            ..Default::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        OssObjAddDto {
            path: Some("/storage/a".to_string()),
            hash: Some(Some("a".repeat(64))),
            ..Default::default()
        }
        .validate()
        .is_ok()
    );
    assert!(
        OssObjAddDto {
            path: Some("/storage/a".to_string()),
            hash: Some(Some("a".repeat(65))),
            ..Default::default()
        }
        .validate()
        .is_err()
    );
}

fn valid_obj_ref() -> OssObjRefAddDto {
    OssObjRefAddDto {
        obj_id: Some(U64::from(1u64)),
        bucket_id: Some(U64::from(1u64)),
        name: Some("report.pdf".to_string()),
        download_url: Some("/oss/file/download/1".to_string()),
        ..Default::default()
    }
}

#[test]
fn obj_ref_lengths_match_model_comments() {
    // name: `@len 1..=100`；ext: `@len 0..=10`；download_url: `@len 1..=200`
    assert!(valid_obj_ref().validate().is_ok());

    assert!(
        OssObjRefAddDto {
            name: Some("a".repeat(101)),
            ..valid_obj_ref()
        }
        .validate()
        .is_err()
    );
    assert!(
        OssObjRefAddDto {
            ext: Some(Some("a".repeat(11))),
            ..valid_obj_ref()
        }
        .validate()
        .is_err()
    );
    assert!(
        OssObjRefAddDto {
            download_url: Some("a".repeat(201)),
            ..valid_obj_ref()
        }
        .validate()
        .is_err()
    );
    assert!(
        OssObjRefAddDto {
            download_url: None,
            ..valid_obj_ref()
        }
        .validate()
        .is_err()
    );
}
