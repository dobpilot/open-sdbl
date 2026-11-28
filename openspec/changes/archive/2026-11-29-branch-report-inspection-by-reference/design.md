# Design

## Context

In the inspected UNF base, the variant `Основной` has link `e1cib/data/Справочник.ВариантыОтчетов?ref=93fe02d78b8d8e9911f1eb702409a1a0`. Its `Отчет` attribute points to the registered report `Анализ продаж по менеджерам`. The ERF descriptor names it `ВнешнийОтчетДляУНФ`. Its template `ОсновнаяСхемаКомпоновкиДанных` has one query dataset, `НаборДанных1`, which reads `РегистрНакопления.Продажи.Обороты(, , Авто, )`. Other variants in the same base point to metadata identifiers such as the one whose `ПолноеИмя` is `Отчет.АнализНДФЛ`.

## Client query

Bind the copied variant link to `$1`. The query owns the two BSP catalog names and the external template name. The service returns the existing `name text, query text` columns.

```sql
SELECT * FROM onec_dcs_queries(
    CASE onec_ref_type(onec_get_attribute_text($1, 'Отчет'))
        WHEN 'Справочник.ДополнительныеОтчетыИОбработки' THEN
            onec_show_external(
                onec_get_attribute_text($1, 'Отчет'),
                'Макеты.ОсновнаяСхемаКомпоновкиДанных'
            )
        WHEN 'Справочник.ИдентификаторыОбъектовМетаданных' THEN
            onec_show_metadata(
                onec_get_metadata_ref(
                    onec_get_attribute_text($1, 'Отчет.ПолноеИмя'),
                    'ОсновнаяСхемаКомпоновкиДанных'
                )
            )
        ELSE NULL
    END
);
```

## Decisions

1. **Read the type from the link.** Share the internal navigation-link parser with object lookup, including percent decoding, identifier checks and the 32-digit hexadecimal reference. Return the decoded type exactly as supplied. A call on a literal link requires no metadata lookup, row read or authorization decision about its target. A call on a reference obtained from an attribute still depends on the authorized attribute read.
2. **Represent simple CASE in the inspection argument grammar.** The selector, match values and results accept the existing text expressions (literal, parameter, NULL, scalar service call) and nested simple CASE. Parsing and parameter discovery visit the complete expression. Bind validates wire values and protocol limits. Service-specific validation, resource reads and decoding within a branch happen when its expression is evaluated. Existing SDBL and catalog SQL continue through their own routes.
3. **Keep lookup within the selected ERF.** Expand a relative child path with the internal root of the authorized, currently loaded package. Reuse the existing case-insensitive exact lookup and source reader. Discovery still supplies copyable full paths, including the root for object BSL. The relative template name identifies a declared child. Resolving an external report's assigned main-schema property would be a separate capability.
4. **Keep a reference stable during execution.** Store the target of each authorized reference-valued attribute step by its input link and field. Direct reads and dotted paths reuse that target for the rest of the execution. Each new execution starts with an empty map. Reads of the target object and report storage retain their own permission checks.
5. **Apply null handling at the receiving argument.** Both discovery calls treat an evaluated NULL filter as omitted. Wire text is checked for UTF-8 and zero bytes at Bind, including parameters used only in unselected expressions.

## Limits and verification

The example contains eight service calls, exactly the current parser budget. Preserve that allowance and bound CASE nesting and total arms across the entire expression, including branches that will be skipped. Excessive complexity returns `54000`. Apply the consuming function's size limit to the selected text, so valid schema XML can exceed the metadata path limit. These changes fit the gateway crate and need no new production dependency.

Use the existing report variant and registered ERF protocol fixtures for repeatable tests. Count backing reads in both branches. For live acceptance, supply the measured external variant and an ordinary variant from the same UNF base to the same prepared query. Compare each result with the corresponding explicit inspection chain.
