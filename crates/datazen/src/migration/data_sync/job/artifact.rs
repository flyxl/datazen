//! 准备产物：不可变 ChangeSet 块（§5.1）。
//!
//! 块记录 relation identity、typed PK、before/after 行证据与 operation；
//! 按 payload digest 冻结，apply 重验指纹，禁止客户端在 apply 时改写值。

use datazen_driver_api::Value;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{BufWriter, Write};

use crate::migration::data_sync::model::{ChangeOperation, Endpoint, Row};

/// 一个参与同步的关系的稳定身份（database/schema/table）。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelationIdentity {
    pub database: String,
    pub schema: Option<String>,
    pub table: String,
}

/// 一块不可变的行级变更证据。比较阶段产出，review 后原样封存。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeBlock {
    pub relation: RelationIdentity,
    pub operation: ChangeOperation,
    /// 类型化主键值（复合键按相同顺序；禁止 NULL key）。
    pub key: Vec<Value>,
    /// 目标侧旧值证据（UPDATE/DELETE）；INSERT 为 None。
    pub before: Option<Row>,
    /// 源侧新值（INSERT/UPDATE）；DELETE 为 None。
    pub after: Option<Row>,
    pub column_names: Vec<String>,
    /// 主键列名（与 key 同序）。
    pub pk_columns: Vec<String>,
    /// UPDATE 变更列；INSERT/DELETE 为空。
    #[serde(default)]
    pub changed_columns: Vec<String>,
    /// 源侧表名（relation 是目标侧；源表可与目标表不同名）。
    pub source_table: String,
}

/// 每张表的列/类型/PK 元数据，apply 生成参数化 SQL 时复用。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnMeta {
    pub name: String,
    pub data_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableMeta {
    pub relation: RelationIdentity,
    pub columns: Vec<ColumnMeta>,
    pub pk_columns: Vec<String>,
    /// prepare 观察到但无需写入的相同行数（review 面板的基线）。
    #[serde(default)]
    pub unchanged_count: usize,
    /// 该表读取时使用的源侧过滤（重验/预览必须复用同一过滤）。
    #[serde(default)]
    pub source_filter: Option<crate::migration::data_sync::filter::SyncSourceFilter>,
}

/// ChangeSet 的不可变产物。`digest` 冻结块内容，apply 前必须与目标侧重验一致。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeSetArtifact {
    pub plan_id: String,
    pub source: Endpoint,
    pub target: Endpoint,
    pub family: String,
    pub mappings: Vec<crate::migration::data_sync::model::TableMapping>,
    pub blocks: Vec<ChangeBlock>,
    pub table_meta: Vec<TableMeta>,
    /// apply 重验用：源/目标各自表结构指纹。
    pub structure_fingerprint: String,
    pub digest: String,
    pub created_at: String,
}

/// Canonical serde bytes streamed through one small, reused buffer, without
/// a second payload. Keep the previous digest state if serialization fails.
pub(super) struct CanonicalJsonDigest(BufWriter<Sha256>);

impl CanonicalJsonDigest {
    const BUFFER_BYTES: usize = 256;
    pub(super) fn new() -> Self {
        Self(BufWriter::with_capacity(Self::BUFFER_BYTES, Sha256::new()))
    }
    pub(super) fn update(&mut self, bytes: &[u8]) {
        // json() always empties the buffer before publishing its hash state.
        self.0.get_mut().update(bytes);
    }
    pub(super) fn json<T: Serialize + ?Sized>(&mut self, value: &T) {
        let previous = self.0.get_ref().clone();
        let serialized = serde_json::to_writer(&mut self.0, value).is_ok();
        // Sha256's Write is infallible; flush also discards any buffered
        // partial JSON before restoring the previous state on failure.
        if self.0.flush().is_err() {
            self.0 = BufWriter::with_capacity(Self::BUFFER_BYTES, previous);
        } else if !serialized {
            *self.0.get_mut() = previous;
        }
    }
    pub(super) fn finish(&self) -> String {
        format!("{:x}", self.0.get_ref().clone().finalize())
    }
}

/// 规范序列化后的内容摘要（sha256 hex），作为冻结 payload 摘要。
pub fn artifact_digest(blocks: &[ChangeBlock], source: &Endpoint, target: &Endpoint) -> String {
    let mut hasher = CanonicalJsonDigest::new();
    for block in blocks {
        hasher.json(block);
        hasher.update(b"|");
    }
    hasher.json(source);
    hasher.json(target);
    hasher.finish()
}

/// 表结构指纹（sha256 of canonical TableSchema JSON）。
pub fn structure_fingerprint<'a>(
    pairs: impl IntoIterator<Item = &'a datazen_driver_api::TableSchema>,
) -> String {
    let mut hasher = CanonicalJsonDigest::new();
    for schema in pairs {
        hasher.json(schema);
        hasher.update(b"|");
    }
    hasher.finish()
}

#[cfg(test)]
mod tests;
