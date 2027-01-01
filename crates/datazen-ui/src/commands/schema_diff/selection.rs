//! Catalog loading, selection and restoration for the two endpoints.
//! Results from a previous request cannot update the current selection.
//! Keep selected keys in insertion order for consistent config export.

use super::identity::{
    schema_diff_object_identity_key, SchemaDiffObjectIdentityVm, SchemaDiffObjectKindVm,
    OBJECT_KINDS,
};

/// One side's per-kind load errors (React `Partial<Record<kind, error>>`
/// — a per-kind lookup, not an ordered set; the kind has no Ord).
pub type ObjectLoadErrors = Vec<(SchemaDiffObjectKindVm, String)>;

pub use datazen_sql::schema::DatabaseObject;

/// `normalizeObject`: the row becomes an identity under the walk's
/// kind; the driver's optional trigger/routine fields survive, the
/// rest is `?? null`.
pub fn normalize_object(
    object: &DatabaseObject,
    kind: SchemaDiffObjectKindVm,
) -> SchemaDiffObjectIdentityVm {
    SchemaDiffObjectIdentityVm {
        kind,
        schema: object.schema.clone(),
        name: object.name.clone(),
        signature: object.signature.clone(),
        target_schema: object.target_schema.clone(),
        target_name: object.target_name.clone(),
    }
}

/// One endpoint's `listObjects` fold: the per-kind answers (in walk
/// order) become the identity list plus the per-kind error pairs —
/// a failed kind's rows are simply not reported.
pub fn list_objects_fold(
    answers: &[(SchemaDiffObjectKindVm, Result<Vec<DatabaseObject>, String>)],
) -> (Vec<SchemaDiffObjectIdentityVm>, ObjectLoadErrors) {
    let mut objects = Vec::new();
    let mut errors: ObjectLoadErrors = Vec::new();
    for (kind, answer) in answers {
        match answer {
            Ok(rows) => objects.extend(rows.iter().map(|row| normalize_object(row, *kind))),
            Err(message) => errors.push((*kind, message.clone())),
        }
    }
    (objects, errors)
}

/// The lifecycle evidence (`catalogLoadState`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CatalogLoadState {
    #[default]
    NeverStarted,
    Loading,
    Completed,
    Invalidated,
}

/// The side a selection belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectSide {
    Source,
    Target,
}

/// `SchemaDiffObjectCatalog`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SchemaDiffObjectCatalog {
    pub source_objects: Vec<SchemaDiffObjectIdentityVm>,
    pub target_objects: Vec<SchemaDiffObjectIdentityVm>,
}

/// `SchemaDiffObjectSelectionRestore`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SchemaDiffObjectSelectionRestore {
    pub missing_source: usize,
    pub missing_target: usize,
}

/// The two endpoints' load errors (`SchemaDiffObjectLoadErrors`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SchemaDiffObjectLoadErrors {
    pub source: ObjectLoadErrors,
    pub target: ObjectLoadErrors,
}

/// `useSchemaDiffUnifiedObjects()`'s state machine.
#[derive(Clone, Default)]
pub struct ObjectSelectionState {
    source_objects: Vec<SchemaDiffObjectIdentityVm>,
    target_objects: Vec<SchemaDiffObjectIdentityVm>,
    selected_source_keys: Vec<String>,
    selected_target_keys: Vec<String>,
    errors: SchemaDiffObjectLoadErrors,
    request_id: u64,
    catalog_load_state: CatalogLoadState,
}

impl ObjectSelectionState {
    crate::state_macros::getters! {
        /// `catalogLoadState`.
        pub catalog_load_state: CatalogLoadState;
        /// `sourceObjects` / `targetObjects`.
        pub source_objects: &[SchemaDiffObjectIdentityVm] => borrow;
        pub target_objects: &[SchemaDiffObjectIdentityVm] => borrow;
        /// `selectedSourceKeys` / `selectedTargetKeys` (insertion order).
        pub selected_source_keys: &[String] => borrow;
        pub selected_target_keys: &[String] => borrow;
    }

    /// `selectedSourceObjects` / `selectedTargetObjects`: the selected
    /// objects, in catalog order.
    pub fn selected_source_objects(&self) -> Vec<SchemaDiffObjectIdentityVm> {
        self.source_objects
            .iter()
            .filter(|object| {
                self.selected_source_keys
                    .contains(&schema_diff_object_identity_key(object))
            })
            .cloned()
            .collect()
    }

    pub fn selected_target_objects(&self) -> Vec<SchemaDiffObjectIdentityVm> {
        self.target_objects
            .iter()
            .filter(|object| {
                self.selected_target_keys
                    .contains(&schema_diff_object_identity_key(object))
            })
            .cloned()
            .collect()
    }

    /// `errors`.
    pub fn errors(&self) -> &SchemaDiffObjectLoadErrors {
        &self.errors
    }

    /// `load`'s entry: mint the request id and mark the lifecycle
    /// loading. The host walks the kinds per endpoint and calls
    /// [`on_load_answer`] with this id.
    pub fn begin_load(&mut self) -> u64 {
        self.catalog_load_state = CatalogLoadState::Loading;
        self.reserve_load()
    }

    pub(crate) fn reserve_load(&mut self) -> u64 {
        self.request_id += 1;
        self.request_id
    }

    /// `load`'s completion: install both endpoints' answers. A
    /// superseded request's answer is dropped whole (`None`) — its
    /// state changes nothing. Newly discovered schema objects are
    /// opt-in: the selections reset (this preserves the existing
    /// table-only migration scope and prevents surprise DDL).
    pub fn on_load_answer(
        &mut self,
        request_id: u64,
        source: (Vec<SchemaDiffObjectIdentityVm>, ObjectLoadErrors),
        target: (Vec<SchemaDiffObjectIdentityVm>, ObjectLoadErrors),
    ) -> Option<SchemaDiffObjectCatalog> {
        if request_id != self.request_id {
            return None;
        }
        self.catalog_load_state = CatalogLoadState::Completed;
        self.source_objects = source.0.clone();
        self.target_objects = target.0.clone();
        self.selected_source_keys.clear();
        self.selected_target_keys.clear();
        self.errors = SchemaDiffObjectLoadErrors {
            source: source.1,
            target: target.1,
        };
        Some(SchemaDiffObjectCatalog {
            source_objects: source.0,
            target_objects: target.0,
        })
    }

    /// `clear`: bump the request id (an in-flight load can no longer
    /// publish), flip a started lifecycle to `invalidated`, empty
    /// everything. A never-started lifecycle stays `never-started`.
    pub fn clear(&mut self) {
        self.request_id += 1;
        self.catalog_load_state = match self.catalog_load_state {
            CatalogLoadState::NeverStarted => CatalogLoadState::NeverStarted,
            _ => CatalogLoadState::Invalidated,
        };
        self.source_objects.clear();
        self.target_objects.clear();
        self.selected_source_keys.clear();
        self.selected_target_keys.clear();
        self.errors = SchemaDiffObjectLoadErrors::default();
    }

    /// `restoreSelection`: intersect the desired objects with the
    /// catalog by identity key (deduped, desired order) and report
    /// how many were missing per side.
    pub fn restore_selection(
        &mut self,
        catalog: &SchemaDiffObjectCatalog,
        desired_source: &[SchemaDiffObjectIdentityVm],
        desired_target: &[SchemaDiffObjectIdentityVm],
    ) -> SchemaDiffObjectSelectionRestore {
        let restore_side = |desired: &[SchemaDiffObjectIdentityVm],
                            catalog: &[SchemaDiffObjectIdentityVm]|
         -> (Vec<String>, usize) {
            let known: std::collections::HashSet<String> = catalog
                .iter()
                .map(schema_diff_object_identity_key)
                .collect();
            let mut selected: Vec<String> = Vec::new();
            for object in desired {
                let key = schema_diff_object_identity_key(object);
                if known.contains(&key) && !selected.contains(&key) {
                    selected.push(key);
                }
            }
            let missing = desired.len() - selected.len();
            (selected, missing)
        };
        let (source_keys, missing_source) = restore_side(desired_source, &catalog.source_objects);
        let (target_keys, missing_target) = restore_side(desired_target, &catalog.target_objects);
        self.selected_source_keys = source_keys;
        self.selected_target_keys = target_keys;
        SchemaDiffObjectSelectionRestore {
            missing_source,
            missing_target,
        }
    }

    /// `toggle(side, object)`: insert or remove the identity key,
    /// keeping insertion order.
    pub fn toggle(&mut self, side: ObjectSide, object: &SchemaDiffObjectIdentityVm) {
        let keys = match side {
            ObjectSide::Source => &mut self.selected_source_keys,
            ObjectSide::Target => &mut self.selected_target_keys,
        };
        let key = schema_diff_object_identity_key(object);
        match keys.iter().position(|k| *k == key) {
            Some(index) => {
                keys.remove(index);
            }
            None => keys.push(key),
        }
    }

    /// `selectAll(side, selected)`: every catalog key, or none.
    pub fn select_all(&mut self, side: ObjectSide, selected: bool) {
        let (objects, keys) = match side {
            ObjectSide::Source => (&self.source_objects, &mut self.selected_source_keys),
            ObjectSide::Target => (&self.target_objects, &mut self.selected_target_keys),
        };
        *keys = if selected {
            objects
                .iter()
                .map(schema_diff_object_identity_key)
                .collect()
        } else {
            Vec::new()
        };
    }
}

#[cfg(test)]
mod tests;
