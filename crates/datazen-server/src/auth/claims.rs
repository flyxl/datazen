//! id_token claims 校验的**手工收尾段**与 claims → 身份映射（web-server-host §4.2）。
//!
//! §4.2 校验表由两层闭合：签名 / `iss` / `aud` / `exp` / 时钟偏移交给
//! `jsonwebtoken` crate（[`super::oidc`] 里构造 `Validation`）；本模块补
//! crate 不覆盖的四项——`nonce`（重放的 id_token 因此不可用）、`azp`
//! （多 audience 时必须等值于本服务 client id）、`sub` 非空、`iat` 区间
//! （不得超出时钟偏移容差出现在未来）。
//!
//! ## 身份映射（§4.2 membership 行）
//!
//! 外部 subject（`sub`）必须映射到本组织内**已启用**的 membership，否则
//! 拒绝登录——**不在登录时隐式开户**。查询走管理库 `memberships` 表
//! （`PolicyService::create_membership` 的落库处，`external_subject` 列即
//! 为本用途设计）；`Role` 解码用 [`crate::policy::Role::from_db`] 的既有
//! 词表，不另立角色名。对外一律使用 `principalId`，不转发 IdP 原始标识。
//!
//! ## `client_binding`（§4.3）
//!
//! v1 形态 = `sha256(User-Agent) 的 hex | "web-v1"`。完整的「浏览器实例
//! 指纹（UA 摘要 + 客户端实例标识）」需要持久的实例 cookie，属于 §4.5
//! 风险信号切片；本形态保证列非空（存储层要求），并保留 UA 突变检测的
//! 输入位。

use rusqlite::params;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::policy::Role;
use crate::storage::{AdminStore, StorageError};

/// §4.2 手工校验项的拒绝原因。**仅供日志与审计**：HTTP 层把全部变体统一
/// 映射为 401 脱敏文案（§9.2 的「OIDC 校验失败」行），不区分细节。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimsRejection {
    /// `sub` 缺失或为空。
    MissingSubject,
    /// `nonce` 与登录事务记录不一致（含缺失）。
    NonceMismatch,
    /// `aud`/`azp` 与本服务 client id 不一致（多 audience 缺 `azp` 同罪）。
    AudienceMismatch,
    /// `iat` 超出时钟偏移容差出现在未来。
    IssuedInFuture,
}

/// id_token 的 claims 投影：只取本刀消费的字段，未知字段由 serde 忽略
/// （IdP 自由扩展自己的 claim，RP 不得因未知字段拒绝）。
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct IdTokenClaims {
    pub iss: String,
    pub sub: String,
    /// 字符串或字符串数组（OIDC Core 两种 wire 形态都合法）。
    #[serde(default)]
    pub aud: serde_json::Value,
    pub exp: i64,
    #[serde(default)]
    pub iat: Option<i64>,
    #[serde(default)]
    pub nonce: Option<String>,
    #[serde(default)]
    pub azp: Option<String>,
    /// IdP 认证时刻（unix 秒；§4.3 `auth_time` 的来源，缺失回落到当前）。
    #[serde(default)]
    pub auth_time: Option<i64>,
}

impl IdTokenClaims {
    /// `aud` 的取值集合（两种 wire 形态归一）。
    pub fn audience_values(&self) -> Vec<&str> {
        match &self.aud {
            serde_json::Value::String(single) => vec![single.as_str()],
            serde_json::Value::Array(items) => items
                .iter()
                .filter_map(|item| item.as_str())
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        }
    }
}

/// 常量时间相等比较（§5.1 同一原语：`state` 与 `nonce` 都经它比较——
/// 手写 XOR 折叠不进安全面，与 `crate::csrf` 同一条纪律）。
pub(crate) fn constant_time_eq(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

/// §4.2 手工校验四项（`nonce` / `azp` / `sub` / `iat`）。`now_secs` 与
/// `leeway_secs` 由调用方注入（部署配置的时钟偏移容差，§4.2「允许 60 秒」
/// 是首版建议值而非协议常量）。
pub fn verify_nonce_azp_subject_and_iat(
    claims: &IdTokenClaims,
    expected_nonce: &str,
    client_id: &str,
    now_secs: u64,
    leeway_secs: u64,
) -> Result<(), ClaimsRejection> {
    // sub：稳定主体标识，缺失即无法映射（映射结果是否在册由 membership 决定）。
    if claims.sub.trim().is_empty() {
        return Err(ClaimsRejection::MissingSubject);
    }
    // nonce：与登录事务记录一致（重放的 id_token 携带别的 nonce 或缺 nonce）。
    match claims.nonce.as_deref() {
        Some(nonce) if constant_time_eq(nonce, expected_nonce) => {}
        _ => return Err(ClaimsRejection::NonceMismatch),
    }
    // azp：出现即必须等值于本服务 client id；多 audience 时必须出现。
    let audience = claims.audience_values();
    match claims.azp.as_deref() {
        Some(azp) if !constant_time_eq(azp, client_id) => {
            return Err(ClaimsRejection::AudienceMismatch);
        }
        Some(_) => {}
        None if audience.len() > 1 => return Err(ClaimsRejection::AudienceMismatch),
        None => {}
    }
    // iat：签名时刻不得「来自未来」（超出偏移容差）——时钟漂移的 IdP
    // 与伪造的 exp/iat 都被这一条拦下；缺失合法（OIDC Core 中 iat 可选）。
    if let Some(iat) = claims.iat {
        if iat < 0 || iat > (now_secs as i64) + (leeway_secs as i64) {
            return Err(ClaimsRejection::IssuedInFuture);
        }
    }
    Ok(())
}

/// claims → 身份映射的结果（§4.2 membership 行的通过面）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedIdentity {
    pub organization_id: String,
    pub principal_id: String,
    pub role: Role,
}

/// 外部 subject → 本组织已启用 membership 的映射（§4.2：不在登录时隐式
/// 开户）。无启用行 → `Ok(None)`（HTTP 层 403）；`role_id` 越出词表是
/// 存储事实错误（与 [`crate::policy`] 的读侧同款处理）。
pub fn resolve_membership(
    store: &AdminStore,
    organization_id: &str,
    external_subject: &str,
) -> Result<Option<ResolvedIdentity>, StorageError> {
    if external_subject.trim().is_empty() {
        return Ok(None);
    }
    let conn = store.lock_for_adapter()?;
    let rows = conn
        .prepare(
            "SELECT principal_id, role_id, enabled FROM memberships
             WHERE organization_id = ?1 AND external_subject = ?2",
        )
        .and_then(|mut stmt| {
            stmt.query_map(params![organization_id, external_subject], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)? != 0,
                ))
            })
            .and_then(|mapped| mapped.collect::<Result<Vec<_>, _>>())
        })
        .map_err(|source| StorageError::Query(format!("claims: membership lookup: {source}")))?;

    let mut enabled: Vec<(String, Role)> = Vec::new();
    for (principal_id, role_raw, is_enabled) in rows {
        if !is_enabled {
            continue; // 禁用的 membership 不参与映射（§4.2 / §4.5）
        }
        let role = Role::from_db(&role_raw).ok_or_else(|| {
            StorageError::Query(format!(
                "claims: memberships has an unknown role `{role_raw}`"
            ))
        })?;
        enabled.push((principal_id, role));
    }
    // 多个不同 principal 命中同一 external_subject = 部署配置歧义：对请求方
    // 一律按「无启用 membership」回 403（不泄漏配置内部事实），运维事实由
    // 调用方落日志。
    let mut distinct = enabled.clone();
    distinct.dedup_by(|a, b| a.0 == b.0);
    if distinct.len() > 1 {
        tracing::warn!(
            organization = %organization_id,
            "external_subject maps to multiple enabled principals; refusing the login"
        );
        return Ok(None);
    }
    Ok(distinct
        .into_iter()
        .next()
        .map(|(principal_id, role)| ResolvedIdentity {
            organization_id: organization_id.to_owned(),
            principal_id,
            role,
        }))
}

/// §4.3 `client_binding` 的 v1 形态：UA 摘要（hex）+ 实例标识占位。永远
/// 非空（存储层 `client_binding must not be blank`）。
pub fn user_agent_digest(user_agent: Option<&str>) -> String {
    let digest = Sha256::digest(user_agent.unwrap_or("").as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("ua:{hex}|web-v1")
}

#[cfg(test)]
mod tests;
