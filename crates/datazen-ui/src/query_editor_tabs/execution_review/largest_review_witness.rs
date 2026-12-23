use super::super::largest_target::{self, ModelTarget, PlanRefusal};
use super::*;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Refused {
    Owner,
    Draft,
    Selection,
    Policy,
    Target,
    Plan(PlanRefusal),
    Consumed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Policy {
    safe: bool,
    confirm: bool,
}

impl Policy {
    fn read(s: &AppState) -> Result<Self, Refused> {
        Ok(Self {
            safe: s
                .desktop
                .read_native_safe_mode()
                .map_err(|_| Refused::Policy)?,
            confirm: s
                .desktop
                .confirm_dangerous_execution()
                .ok_or(Refused::Policy)?,
        })
    }
    fn classify(self, sql: &str) -> (Disposition, ReviewDisplay) {
        evaluate(sql, Some(self.safe), Some(self.confirm))
    }
}

fn plan(s: &AppState, owner: &AskOwner) -> Result<ModelTarget, Refused> {
    if !matches!(s.sqlite_query_review_guard(Some(owner)), Guard::Scoped(_)) {
        return Err(Refused::Owner);
    }
    if s.sql.has_query_execution_selection() {
        return Err(Refused::Selection);
    }
    let result =
        largest_target::plan_for_review_model(s.sql.doc(), s.sql.selection().main().head, |doc| {
            execution_ask::canonical_ranges(doc, s.desktop.editor_statement_ranges(doc))
                .map_err(|_| ())
        });
    if !matches!(s.sqlite_query_review_guard(Some(owner)), Guard::Scoped(_)) {
        return Err(Refused::Owner);
    }
    result.map_err(Refused::Plan)
}

// Intentionally has no issue/submit call or mutation to the real review queue.
pub(super) struct Witness(Option<(Pending, ModelTarget, Policy)>);
impl Witness {
    pub(super) fn freeze(s: &AppState) -> Result<Self, Refused> {
        if s.query_review_pending() {
            return Err(Refused::Owner);
        }
        let Some(owner) = s.query_ask_owner() else {
            return Err(Refused::Owner);
        };
        let proof = plan(s, &owner)?;
        let sql = proof.bytes(s.sql.doc()).ok_or(Refused::Target)?.to_owned();
        if authored_sqlite_transaction_control(&sql)
            && !s.desktop.supports_native_query_transactions()
        {
            return Err(Refused::Target);
        }
        let policy = Policy::read(s)?;
        let (decision, display) = policy.classify(&sql);
        if decision != Disposition::Review {
            return Err(Refused::Policy);
        }
        let viewport = s.query_editor_viewport().ok_or(Refused::Owner)?;
        let editor_tab = s.tabs.selected().ok_or(Refused::Owner)?.id;
        let (identity, revision) = s.sql.query_document_stamp();
        let p = Pending {
            viewport,
            owner,
            editor_tab,
            generation: s.query_generation,
            editor_identity: Rc::clone(identity),
            revision,
            selection: s.sql.selection().clone(),
            sql,
            terminator_preserved: false,
            opener: Opener::Editor,
            display,
            copied_until: None,
        };
        if !p.owns(s) {
            return Err(Refused::Draft);
        }
        Ok(Self(Some((p, proof, policy))))
    }

    pub(super) fn validate(&mut self, s: &AppState) -> Result<(), Refused> {
        let (p, old, policy) = self.0.take().ok_or(Refused::Consumed)?;
        if !p.same_focus_owner(s) {
            return Err(Refused::Owner);
        }
        if !p.owns(s) {
            return Err(Refused::Draft);
        }
        let fresh = plan(s, &p.owner)?;
        if fresh != old || fresh.bytes(s.sql.doc()) != Some(p.sql.as_str()) {
            return Err(Refused::Target);
        }
        let current = Policy::read(s)?;
        if current != policy || current.classify(&p.sql).0 != Disposition::Review {
            return Err(Refused::Policy);
        }
        Ok(())
    }

    pub(super) fn sql(&self) -> &str {
        self.0.as_ref().unwrap().0.sql.as_str()
    }
}
