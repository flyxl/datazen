use datazen_ui::components::ai::{AiWriteImpact, AiWriteProposal, AiWriteStatement};

pub fn impact(summary: impl Into<String>) -> AiWriteImpact {
    AiWriteImpact {
        statement_count: 0,
        tables: Vec::new(),
        has_where: false,
        destructive: false,
        writes_data: false,
        schema_changes: false,
        summary: summary.into(),
    }
}

pub fn proposal(
    proposal_id: impl Into<String>,
    connection_id: impl Into<String>,
    sql: impl Into<String>,
    expires_at: impl Into<String>,
) -> AiWriteProposal {
    AiWriteProposal {
        proposal_id: proposal_id.into(),
        token: String::new(),
        connection_id: connection_id.into(),
        database: String::new(),
        sql: sql.into(),
        sql_hash: String::new(),
        created_at: String::new(),
        expires_at: expires_at.into(),
        diff: None,
        statements: Vec::new(),
        impact: impact(String::new()),
        production_protected: false,
        apply_allowed: true,
    }
}

pub fn statement(
    index: usize,
    verb: impl Into<String>,
    sql_hash: impl Into<String>,
) -> AiWriteStatement {
    AiWriteStatement {
        index,
        verb: verb.into(),
        table: None,
        has_where: false,
        destructive: false,
        sql_hash: sql_hash.into(),
    }
}
