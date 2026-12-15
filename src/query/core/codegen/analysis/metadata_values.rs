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
