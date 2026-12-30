//! Verbatim ports of the libraries `buildFlatRows.ts` consumes, kept private
//! to the flat-row builder until their formal shard-2 tasks land. One file
//! per React source, so the future move is a directory rename:
//!
//! | file | React source | formal task |
//! | --- | --- | --- |
//! | [`object_filter`] | `lib/objectFilter.ts` | shared API adapter |
//! | [`locator`] | `lib/connectionLocator.ts` (search half) | shard 2, T403 |
//! | [`sql_namespace`] | `lib/sqlNamespace.ts` (tree + navigators) | shard 2, T617 |
//! | [`tree_rules`] | `@datazen/ui` `tree/{geometry,navigation}.ts` | shared tree kit |
//! | [`categories`] | `schema-tree/schemaTreeCategories.ts` | schema-tree family |
//! | [`groups`] | `lib/connectionGroups.ts` (label half) | shard 2, T394 |

pub mod categories;
pub mod groups;
pub mod locator;
pub mod object_filter;
pub mod sql_namespace;
pub mod tree_rules;
