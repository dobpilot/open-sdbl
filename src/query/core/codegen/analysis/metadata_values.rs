//! Storage comparisons against metadata constants with known row identifiers.
use super::super::sources::{MetadataValue, resolve_metadata_value};
use super::{Builder, binary_statistic};
use crate::query::ColumnKind;
use crate::query::analysis::{StageOperand, StagePredicate};
use crate::query::core::ast::{Expression, FieldReference};

impl Builder<'_> {
    /// Keep a VALUE label while estimating the identifier emitted by the compiler.
    pub(super) fn metadata_comparison(
        &self,
        path: &FieldReference<'_, '_>,
        op: &str,
        other: &Expression<'_, '_>,
        scope: &[usize],
    ) -> Option<StagePredicate> {
        // Comparisons of runtime-typed references also test the type discriminator.
        let (field, binding) = self.path_binding(path, scope)?;
        if op == "="
            && self.sources.get(&field.occurrence)?.source.direct
            && let Some((ty, id)) = super::super::expression::reference_pair(binding)
            && let Expression::MetadataValue {
                token,
                kind,
                object,
                value,
            } = other
        {
            let target = self
                .snapshot
                .object_id(
                    crate::query::core::resolve::kind_from_query_name(kind.lexeme)?,
                    object.lexeme,
                )
                .ok()?;
            let number =
                super::super::params::object_type_number(target, token, self.snapshot).ok()?;
            let identifier =
                match resolve_metadata_value(kind, object, value, self.snapshot).ok()? {
                    MetadataValue::Literal(bytes) => Some(binary_statistic(&bytes)),
                    MetadataValue::Lookup(..) => None,
                };
            let mut field = field;
            field.columns = vec![ty.physical_name.clone(), id.physical_name.clone()];
            return Some(StagePredicate::CompoundEquality(
                field,
                binary_statistic(&number.to_be_bytes()),
                identifier,
            ));
        }
        let [column] = binding.columns.as_slice() else {
            return None;
        };
        if !matches!(op, "=" | "<>")
            || !self.sources.get(&field.occurrence)?.source.direct
            || !field.direct_key
            || !matches!(
                column.kind,
                ColumnKind::Reference {
                    runtime_typed: false,
                    ..
                }
            )
        {
            return None;
        }
        // A catalog lookup cannot be replaced with its predefined identifier.
        let Expression::MetadataValue {
            token,
            kind,
            object,
            value,
        } = other
        else {
            return None;
        };
        let bytes = match resolve_metadata_value(kind, object, value, self.snapshot).ok()? {
            MetadataValue::Literal(bytes) => bytes,
            MetadataValue::Lookup(..) => {
                return (op == "=").then_some(StagePredicate::LookupEquality(field));
            }
        };
        let label = format!(
            "{}({}.{}.{})",
            token.lexeme, kind.lexeme, object.lexeme, value.lexeme
        );
        Some(StagePredicate::Compare(
            field,
            op.into(),
            StageOperand::Value {
                label,
                value: Some(binary_statistic(&bytes)),
            },
        ))
    }
}
