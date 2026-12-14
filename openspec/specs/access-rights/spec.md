# access-rights Specification

## Purpose

Define how the library reads who may see what in an information base: the
roles a configuration declares with the rights and row-level restriction
texts they carry, the users of the base with their roles, and the
expansion of a restriction into a condition the compiler applies.

## Requirements

### Requirement: Decode the rights resource of a role
The library SHALL decode a role’s `<guid>.0` Config resource by shape, including
in `ConfigCas`. `RoleRights` SHALL retain the three header flags, one
`ObjectRights` per listed object or member, grant (`1`) or refusal (`-1`) for each
right, restriction conditions and their field identifiers, and template signatures
and bodies. Unsupported format versions SHALL return `MetadataError`.

#### Scenario: Role header flags
- **WHEN** a supported role resource is decoded
- **THEN** the header retains `setForNewObjects`, `setForAttributesByDefault` and
  `independentRightsOfChildObjects`

#### Scenario: A read-only role with a restriction
- **WHEN** the rights resource of `ЧтениеЭлектронныхДокументов` (БП 3.0)
  is decoded
- **THEN** the first object grants `Read`, `View` and `InputByString`,
  `Read` carries the condition starting with
  `#Если &ОграничениеДоступаНаУровнеЗаписейУниверсально #Тогда`, and the
  four templates `ДляОбъекта`, `ДляРегистра`, `ПоЗначениям`,
  `ПоЗначениямРасширенный` are listed

#### Scenario: Refused rights
- **WHEN** a rights list records `-1` for a right
- **THEN** that right is present with `allowed == false`

### Requirement: Name the standard rights
`Right` SHALL name standard platform rights: `Read`, `Insert`, `Update`, `Delete`,
`View`, `Edit`, `InputByString`, interactive and data-history rights, document
posting rights, `TotalsControl`, `Use`, business-process and task rights,
session-parameter `Get` and `Set`, and configuration rights from `Administration`
to `Output`. It SHALL expose platform Russian synonyms where available and carry
other identifiers as `Right::Other(guid)`.

#### Scenario: The reading right
- **WHEN** the identifier `1c87578f-9e09-4ec0-a991-5629c87b1588` is named
- **THEN** it is `Right::Read`, spelled `Чтение`

#### Scenario: An unknown identifier
- **WHEN** an identifier the table does not list is named
- **THEN** it is `Right::Other` with that identifier

#### Scenario: Independently measured configuration rights
- **WHEN** native single-right role resources are decoded
- **THEN** d8682bbb-7800-4aa0-8590-d3cb11fe2a29 is SaveUserData
- **AND** 399d7390-8d83-4a57-b4d7-c902c15b701f is ConfigurationExtensionsAdministration
- **AND** 7b8359dd-7d4e-4bcd-a61c-b4b26eae19c6 is InteractiveOpenExtDataProcessors
- **AND** eb29e198-c338-4a20-a253-be6fc3dd44d9 is InteractiveOpenExtReports
- **AND** the named grants match the retained native positive and cross-negative checks

### Requirement: Catalog the roles of a configuration
The library SHALL list the roles a configuration declares from the roles
collection of the configuration root and name them from their bare-GUID
descriptors: `RoleCatalog` SHALL answer every role with its identifier,
name and synonym, and SHALL find a role by name or by identifier.

#### Scenario: Roles named from descriptors
- **WHEN** the root resource lists two role identifiers and the
  descriptors of both are parsed
- **THEN** the catalog names both and finds `АдминистраторСистемы` by
  name and by identifier

### Requirement: Decode the information-base users
The library SHALL decode `v8users.Data` into `UserData` containing the identifier,
name, full name and role identifiers, without exposing password hashes.
`InfoBaseUser` SHALL combine this data with the row’s name, description, OS login,
e-mail, show-in-list, standard-authentication and administrative flags, and
resolve role names through `RoleCatalog`. A platform without an e-mail column
SHALL yield empty e-mail.

#### Scenario: User record encoding
- **WHEN** the first byte of `Data` gives the length of the following XOR key
- **THEN** decoding the remaining bytes with that key yields the UTF-8 BOM and
  brace-serialized record, with role identifiers in the `{N, <guid>…}` block

#### Scenario: A user with three roles
- **WHEN** the `Data` of `Абдулов (директор)` (УНФ demo) is decoded
- **THEN** the name is `Абдулов (директор)`, the full name
  `Абдулов Юрий Владимирович`, and the roles are the three identifiers
  named `АдминистраторСистемы`, `ПолныеПрава` and
  `ИнтерактивноеОткрытиеВнешнихОтчетовИОбработок` by the catalog

#### Scenario: A user without roles
- **WHEN** the `Data` of a user whose role block is `{0}` is decoded
- **THEN** the role list is empty

#### Scenario: A malformed blob
- **WHEN** the blob is shorter than its key length
- **THEN** decoding fails with a `MetadataError`

#### Scenario: E-mail of a user
- **WHEN** the row of a user carries `Email`
- **THEN** `InfoBaseUser::email` is that text, and `\users` and `\user`
  print it

### Requirement: Expand a restriction text
The library SHALL expand role restriction templates, session expressions and
directives to a condition with its restricted source alias and original join text.
It SHALL bound recursive calls, discard `//` comments and report missing session
values, labelled errors and invalid sources. `ExpandedRestriction::text` SHALL
emit joins between the table and `ГДЕ`.

#### Scenario: Template argument substitution
- **WHEN** the expander reads `#Имя("аргумент", …)` for a template of that name
- **THEN** it unquotes each argument, decodes doubled quotes, and recursively
  substitutes positional `#Параметр(N)` and named signature parameters in the
  template body. A bare template name calls it with no arguments.

#### Scenario: Expansion names and escaped directives
- **WHEN** the expander reads `#ТекущаяТаблица`, `#ИмяТекущейТаблицы` or
  `#ИмяТекущегоПраваДоступа`
- **THEN** it emits the table name, the quoted table name or the Russian right
  name respectively. Anywhere a directive, call or parameter is recognized, `##`
  emits one literal `#`.

#### Scenario: Conditional restriction text
- **WHEN** a restriction uses `#Если <выражение> #Тогда`, `#ИначеЕсли`, `#Иначе`
  and `#КонецЕсли`
- **THEN** expansion keeps the applicable branch. Expressions support session
  `&Параметр` values, strings, expansion names, `Истина`, `Ложь`, `+`, `=`, `<>`,
  `Не`, `И`, `Или`, parentheses and `СтрСодержит`. A missing value names the
  parameter. A result labelled `Ошибка: …` or `НеверноеПраво: …` returns the
  message as an error.

#### Scenario: Restriction source and joins
- **WHEN** expanded text has the form `[ТекущаяТаблица [КАК <псевдоним>] [ИЗ
  <таблица> [КАК <псевдоним>]] [<соединения>]] [ГДЕ] <условие>`
- **THEN** the source names the restricted table by query name or `ТекущаяТаблица`
  and supplies the alias used by the condition. Another table or a comma-separated
  second source produces an error identifying it. Joins are returned verbatim for
  the compiler.

#### Scenario: Universal restriction branch
- **WHEN** the condition of `ЧтениеЭлектронныхДокументов` is expanded
  with `ОграничениеДоступаНаУровнеЗаписейУниверсально = Истина`,
  `СпискиСОтключеннымОграничениемЧтения = "Все"` and
  `ВерсииШаблоновОграниченияДоступа = ",ДляОбъекта9,"`
- **THEN** the result is the condition `ИСТИНА` from the template
  `ДляОбъекта`

#### Scenario: Outdated template
- **WHEN** the same condition is expanded with
  `ВерсииШаблоновОграниченияДоступа = ""`
- **THEN** expansion fails with the message starting `Ошибка: Требуется
  обновить шаблон`

#### Scenario: Missing session parameter
- **WHEN** the same condition is expanded without
  `СпискиСОтключеннымОграничениемЧтения`
- **THEN** expansion fails naming that parameter

#### Scenario: The source description of the full form
- **WHEN** a template expands to
  `ТекущаяТаблица ИЗ #ТекущаяТаблица КАК ТекущаяТаблица ГДЕ <условие>`
  for `Справочник.Файлы`
- **THEN** the condition is `<условие>` with the alias
  `ТекущаяТаблица`, and the table name stands where the directive was

#### Scenario: A source that is another table
- **WHEN** the description reads `ИЗ Справочник.Другой КАК Т`
- **THEN** expansion fails naming that table

#### Scenario: A parameter by number
- **WHEN** the body `Итого = #Параметр(1)` is called as `#Шаблон("10")`
- **THEN** the text is `Итого = 10`

#### Scenario: An argument carrying quotes
- **WHEN** the body `ВидДокумента = #ВидДокумента` of `Шаблон1(ВидДокумента)`
  is called with the argument `"""Накладная"""`
- **THEN** the text is `ВидДокумента = "Накладная"`

#### Scenario: The escaped number sign
- **WHEN** a body reads `#Параметр(1) ## #Параметр(2)`
- **THEN** one `#` stands between the arguments, and `##Если` is text,
  not a directive

#### Scenario: A call without the parenthesis
- **WHEN** the restriction of a role reads `#ЧтениеШаблоновПроцессов`
  and the role carries a template of that name
- **THEN** the body of that template stands in its place, and no `#`
  survives the expansion

#### Scenario: A restriction that joins
- **WHEN** the text reads
  `ТекущаяТаблица ИЗ #ТекущаяТаблица КАК Т ЛЕВОЕ СОЕДИНЕНИЕ РегистрСведений.Д КАК Д ПО Т.Ссылка = Д.Объект ГДЕ Д.Поле`
- **THEN** the join clause is answered beside the condition `Д.Поле`,
  and the text written for the compiler carries both

### Requirement: Combine the access of a user's roles
`read_access` SHALL answer, for a set of roles, one object and one
right: `Denied` when no role grants the right; `Unrestricted` when a
role grants it without a restriction, whatever the other roles restrict;
otherwise `Restricted` with the expanded restriction of every granting
role. `Access::condition` SHALL join the restrictions with `ИЛИ` under
one alias, or fail when the aliases differ or when more than one of the
restrictions joins other tables, which cannot be merged.

#### Scenario: One role restricts, another grants freely
- **WHEN** a user holds a role restricting `Чтение` of a catalog and a
  role granting it without restriction
- **THEN** the access is `Unrestricted`

#### Scenario: Two restricting roles
- **WHEN** both roles restrict the right with conditions `А` and `Б`
- **THEN** the access is `Restricted` and its condition is `(А) ИЛИ (Б)`

#### Scenario: No role grants
- **WHEN** no role of the user lists the right as granted
- **THEN** the access is `Denied`

#### Scenario: Two restrictions that join
- **WHEN** two of the granting roles restrict the right with texts that
  join other tables
- **THEN** `Access::condition` fails, saying they cannot be merged

### Requirement: Rights not listed follow the role default
A rights resource records only what differs from the role's default: a
right the resource does not list for an object, and every right of an
object it does not list at all, SHALL count as granted when
`setForNewObjects` holds and as refused otherwise. `RoleRights::grants`
SHALL answer so, and `read_access` SHALL use it, so that `ПолныеПрава`
— which lists nothing but its refusals — grants `Чтение` of every table.

#### Scenario: Full rights role
- **WHEN** `ПолныеПрава` (УНФ) lists only refused interactive deletions
  for `Справочник.Организации`
- **THEN** it grants `Чтение` of the catalog and refuses
  `ИнтерактивноеУдаление`

#### Scenario: Read-only role
- **WHEN** a role without `setForNewObjects` does not list an object
- **THEN** it grants no right on it

### Requirement: Parse a restriction text into its nodes
The library SHALL parse restriction text and template bodies into nodes with byte
offsets. It SHALL retain literals, conditional expressions and branch bodies,
template calls with unquoted arguments, numbered parameters and other names. It
SHALL use the expansion scanner for calls and discard comments as in expansion.
Unbalanced directives SHALL report the missing directive and byte offset.

#### Scenario: Restriction node forms
- **WHEN** the parser reads `#Если <выражение> #Тогда … [#ИначеЕсли …] [#Иначе …]
  #КонецЕсли`, a role template `#Имя(аргументы)`, `#Параметр(N)` or another `#Имя`
- **THEN** it records each conditional branch with its expression and body and the
  alternative body, a call, a numbered parameter or a name, respectively

#### Scenario: Branches and calls
- **WHEN** the restriction of `ЧтениеЭлектронныхДокументов` is parsed
  with the templates of the role
- **THEN** the nodes are one condition whose first branch reads
  `&ОграничениеДоступаНаУровнеЗаписейУниверсально` and whose bodies call
  `ДляОбъекта`

#### Scenario: Unbalanced directives
- **WHEN** a text holds `#Если &П #Тогда ИСТИНА` without `#КонецЕсли`
- **THEN** parsing fails naming `#КонецЕсли` and the offset past the text

#### Scenario: A name is not a call
- **WHEN** a body holds `#ПолеОбъекта` and `#Параметр(2)`
- **THEN** the first is a name node and the second a numbered parameter

### Requirement: Answer a restricted compilation with decisions
The database layer SHALL return one decision per restricted-compilation target
using the user’s role grants for `Чтение`: unrestricted for an unrestricted grant,
the expanded condition for restricted access, or denied when no role grants the
right. Missing current user, unavailable role rights or any expansion error SHALL
fail the whole request. Neither missing data nor partial expansion authorizes
execution.

#### Scenario: A role grants the right outright
- **WHEN** one of the user's roles grants `Чтение` of an object without a
  restriction
- **THEN** the answer carries the unrestricted decision for that target

#### Scenario: No role grants the right
- **WHEN** no role of the user grants `Чтение` of a requested object
- **THEN** the answer carries the denied decision for that target

#### Scenario: An expansion that fails
- **WHEN** the restriction text of one target cannot be expanded
- **THEN** the whole answer fails, naming the target and the reason, and
  no decision set is returned

#### Scenario: A denial admits no row on the server
- **WHEN** a restricted query whose only target is denied runs against a
  live base
- **THEN** the server returns no row of that table, while the same query
  with the unrestricted decision returns rows

#### Scenario: No current user
- **WHEN** a restricted compilation is requested with no current user
- **THEN** the answer fails rather than returning an empty decision set

### Requirement: Answer whether a user can authenticate
`InfoBaseUser` SHALL report login possible exactly when standard 1C authentication
is enabled or the trimmed OS login is nonempty. Visibility in the login list,
administrative rights, roles and name SHALL have no bearing on the result. The
database package and console SHALL use this rule on `InfoBaseUser`.

#### Scenario: Standard authentication
- **WHEN** a user has standard authentication on and no operating-system
  login
- **THEN** the user can authenticate

#### Scenario: Operating-system login
- **WHEN** a user has standard authentication off and an
  operating-system login
- **THEN** the user can authenticate

#### Scenario: Both ways
- **WHEN** a user has both
- **THEN** the user can authenticate

#### Scenario: Neither way
- **WHEN** a user has standard authentication off and a blank
  operating-system login
- **THEN** the user cannot authenticate

#### Scenario: Flags that do not decide
- **WHEN** the same user is asked with the show-in-list and
  administrative flags set and cleared
- **THEN** the answer is the same in every combination

### Requirement: Preserve missing restriction session parameter identity
When restriction expansion reads a session parameter without a value, the database layer SHALL return a structured error containing that parameter's name. Other restriction errors SHALL retain their existing diagnostic category and readable context.

#### Scenario: RLS parameter is absent
- **WHEN** a selected user's `Read` restriction references an unset session parameter
- **THEN** deriving its access fails with a structured missing-session-parameter error carrying the original name

### Requirement: Check every field read for the selected user
The database layer SHALL check every `FieldUsageRequest` read against the selected
user’s loaded role rights and metadata snapshot. Missing user, unread rights,
unresolved field, unsupported path or denial without another grant SHALL fail the
whole check. Table `Read` alone SHALL NOT override explicit custom-member `Read`
refusal. Measured native catalog mappings MAY authorize supported programmatic
reads independently of UI rights.

#### Scenario: A denied attribute is projected
- **WHEN** a role grants object `Read` but explicitly refuses `Read` of a projected custom attribute, and no other role grants that attribute
- **THEN** the complete field check fails before SQL execution

#### Scenario: A second role grants the attribute
- **WHEN** one role refuses an attribute and another role explicitly grants `Read` on both the object and its exact attribute member GUID
- **THEN** that field passes the check

#### Scenario: A field is used only for filtering
- **WHEN** a denied attribute appears in `WHERE` but not the projection
- **THEN** the complete field check fails

#### Scenario: Rights are not loaded
- **WHEN** any role of the selected user has unread or unavailable rights
- **THEN** the complete field check fails rather than treating the missing role as a denial or grant

#### Scenario: An unsupported member path
- **WHEN** a field's rights cannot be mapped unambiguously from the decoded resource and snapshot
- **THEN** the complete field check fails naming the field and reason

#### Scenario: A default flag without an explicit member grant
- **WHEN** an object grants `Read` and its role sets `setForAttributesByDefault`, but an unverified custom attribute has no exact member `Read` grant
- **THEN** the field check fails rather than inferring platform field semantics from the flag

#### Scenario: A standard field without a verified member mapping
- **WHEN** a prepared query reads a standard field without a Config GUID or a measured native mapping, even if the object has `Read`
- **THEN** the field check fails closed and names the mapping limitation

### Requirement: Authorize the value of a verified constant by object Read
For a constant value whose metadata field ID equals the constant ID, the database
layer SHALL use the selected user’s role object `Read` grants independently of
`setForAttributesByDefault`. A denying role grants nothing; another granting role
MAY grant access. Unresolved fields, mismatched IDs, unread rights and unsupported
paths SHALL fail closed.

#### Scenario: The constant value is read without a member entry
- **WHEN** a role grants `Read` of a verified constant and no separate member entry exists
- **THEN** reading its value passes regardless of the default attribute flag

#### Scenario: No role grants the constant
- **WHEN** all selected roles deny the constant's object `Read`
- **THEN** reading its value fails before SQL execution

#### Scenario: Another role grants the constant
- **WHEN** one role denies and another grants object `Read` of the constant
- **THEN** its value passes the field check

#### Scenario: The identifier belongs to another object
- **WHEN** a requested field is not the resolved value of that constant
- **THEN** the constant exception does not authorize it

### Requirement: Preserve unsupported custom member authorization
Until a native member rule is implemented with its measured mapping, custom attributes and standard fields SHALL retain their existing authorization boundary. Native `View` permissions SHALL NOT be renamed into member `Read` permissions.

#### Scenario: A custom attribute has no exact member Read grant
- **WHEN** an unmeasured custom attribute has no supported exact member `Read` grant
- **THEN** the field check retains its existing fail-closed result

### Requirement: Authorize measured native member mappings
The SDK SHALL use verified native standard-field and default-attribute permission mappings when available. Explicit denials, missing rights, unresolved fields, unsupported paths and unknown defaults SHALL remain fail closed. Object Read alone SHALL NOT be accepted as proof for unmeasured standard fields. RLS and separation checks SHALL remain applicable.

#### Scenario: Verified standard field
- **WHEN** a field has a measured native member mapping and a selected role grants its required permissions
- **THEN** the field passes without bypassing object or row authorization

#### Scenario: Unsupported mapping
- **WHEN** the field or default rule is not measured
- **THEN** authorization fails before SQL execution

### Requirement: Map verified catalog programmatic reads
For a recognized catalog Config owner with complete own attribute membership and standard settings, the SDK SHALL map existing Ref, Code, Description and DeletionMark fields, and own custom GUIDs with recognized declarations, to the role's object Read authorization when no explicit supported member Read overrides it. This rule SHALL NOT depend on attribute-default flags or UI View/Edit rights. Unverified snapshots, other standard fields and ambiguous member paths SHALL remain fail closed.

#### Scenario: Native catalog has a denied UI View
- **WHEN** the verified own attribute has an explicit UI View refusal but the role grants object Read and has no member Read refusal
- **THEN** its programmatic field read passes without renaming View to Read

#### Scenario: Native catalog has defaults off
- **WHEN** a role grants object Read of a verified catalog and attribute defaults are false
- **THEN** the supported standard and own fields pass the programmatic check

#### Scenario: Object Read is refused
- **WHEN** no selected role grants object Read
- **THEN** all field reads fail before SQL

#### Scenario: No verified Config owner
- **WHEN** a compact or unknown snapshot cannot prove the native catalog membership and settings
- **THEN** the existing unsupported mapping refusal remains

### Requirement: Map verified accumulation register programmatic reads
The SDK SHALL use selected roles’ object Read for verified own GUID dimensions and
resources with recognized nonempty declarations on a recognized native Balance
accumulation register with complete collections. UI View and attribute defaults
SHALL NOT govern these reads. Explicit member Read refusals, RLS and query
compilation SHALL remain effective.

#### Scenario: Unverified accumulation member
- **WHEN** the user is missing, roles are unread, membership is unresolved, a path
  is ambiguous or a standard field is unsupported
- **THEN** the field check fails closed

#### Scenario: Owner Read grants dimension and resource
- **WHEN** a selected role grants owner Read for verified dimension/resource fields with View false and either attribute-default flag
- **THEN** the complete field check succeeds

#### Scenario: Owner Read is absent
- **WHEN** no selected role grants owner Read
- **THEN** reading either field fails before SQL, including an ALLOWED query

#### Scenario: Native membership is unknown
- **WHEN** a field is not proven by complete native dimension/resource collections and a recognized declaration
- **THEN** the native mapping does not grant it

#### Scenario: RLS remains applicable
- **WHEN** verified fields pass their field checks and selected roles restrict owner Read
- **THEN** existing access decisions preserve the restrictions and combine multiple granting roles with OR

### Requirement: Verify only confirmed supported stored-password values
The dependency-free, I/O-free core SHALL verify public `StoredPasswordValue` by
the supplied Python v0.2 algorithm (legacy SHA-1 and IDs 1–3).
`UserData::verify_password` SHALL use confirmed H1/H2 positions and the supported
algorithm/salt suffix in `v8users.Data`. Absence there SHALL yield `INDETERMINATE`
/ `SOURCE_PROFILE_UNCONFIRMED`. Public getters, `Debug`, errors and logs SHALL NOT
expose the stored value.

#### Scenario: Public property is supplied
- **WHEN** a caller supplies a public `StoredPasswordValue` with the
  `public-stored-value-8.3.27` source profile
- **THEN** verification checks the value under its supported algorithm
  without reading or modifying a database

#### Scenario: Unconfirmed blob-derived value
- **WHEN** the source profile is `raw-blob` or any other unrecognized
  value
- **THEN** verification returns `INDETERMINATE` /
  `SOURCE_PROFILE_UNCONFIRMED` even if the text resembles valid `H1,H2`

#### Scenario: Synthetic evidence stays synthetic
- **WHEN** a fixture uses either accepted synthetic source profile
- **THEN** it can verify the algorithm but does not claim successful live
  authentication

#### Scenario: Record carries a stored password
- **WHEN** a `UserData` decoded from a record with a legacy `H1,H2` value
  verifies the password whose SHA-1 is `H1`
- **THEN** the result is `MATCH`, and a wrong password is `NO_MATCH`

#### Scenario: Record without a stored value
- **WHEN** a `UserData` record carries no digest fields at the measured
  position
- **THEN** `verify_password` returns `INDETERMINATE` /
  `SOURCE_PROFILE_UNCONFIRMED` for every candidate

#### Scenario: Stored value stays private
- **WHEN** a `UserData` holding a stored password is formatted for
  diagnostics
- **THEN** neither the hash nor the word "password" appears in its `Debug`
  output

### Requirement: Use explicit verification profiles and defaults
Accepted sources SHALL be `public-stored-value-8.3.27`,
`synthetic-public-stored-value-8.3.27`, `public-stored-value-legacy`, and
`synthetic-public-stored-value-legacy`; others SHALL be unconfirmed.
Defaults SHALL be the first source, password state `unknown`, secondary
mode `NONE`, and unset `record_id`. Sources SHALL assert provenance, not
select algorithms. The `UserData` adapter SHALL NOT default unknown blob
mappings to confirmed sources.

#### Scenario: Default public-property verification
- **WHEN** a caller supplies the public property and candidate without
  overriding verification options
- **THEN** the source is `public-stored-value-8.3.27`, password state is
  `unknown`, secondary mode is `NONE`, and `record_id` is unset

#### Scenario: Legacy source names remain accepted
- **WHEN** either accepted legacy source name is used with a supported
  two-field or four-field value
- **THEN** verification selects the algorithm from the record format and
  ID, without limiting that source name to SHA-1

### Requirement: Preserve input and validate bounded verification options
Verification SHALL accept strings, source profile, password state,
secondary mode, optional non-secret string `record_id`, and nonnegative
integer byte limits. It SHALL validate types/options, character counts,
strict UTF-8 encoding, then byte counts before checking the source.
Defaults SHALL be 1,048,576 candidate bytes and 65,536 stored-value bytes.
Passwords SHALL NOT be trimmed, normalized, case-folded, or truncated.
Rust types MAY make invalid inputs unrepresentable.

#### Scenario: UTF-8 byte limit
- **WHEN** the candidate is `é` and its byte limit is 1
- **THEN** verification returns `LIMIT_EXCEEDED` / `INPUT_TOO_LARGE`
  although the candidate has only one character

#### Scenario: Embedded NUL is part of the password
- **WHEN** a candidate is `a\0b` and H1 is the SHA-1 digest of bytes
  `61 00 62` encoded in canonical Base64
- **THEN** verification hashes all three bytes without truncation

#### Scenario: Whitespace and Unicode are preserved
- **WHEN** candidates differ by a trailing newline, leading whitespace,
  case, or Unicode normalization form
- **THEN** verification hashes each exact UTF-8 byte sequence without
  transforming it

#### Scenario: Invalid input at an untyped boundary
- **WHEN** an adapter accepts a non-string candidate or a negative byte
  limit from an untyped caller
- **THEN** it returns `INVALID_INPUT` / `EXPECTED_STRINGS` or
  `INVALID_INPUT` / `INVALID_LIMIT`, respectively

### Requirement: Preserve input-validation failure reasons
Type/option checks SHALL precede size checks, with `INVALID_INPUT` reasons
`EXPECTED_STRINGS`, `INVALID_METADATA`, `INVALID_PASSWORD_STATE`,
`INVALID_SECONDARY_MODE`, then `INVALID_LIMIT`. Invalid metadata SHALL
clear `record_id`. Invalid Unicode SHALL yield `INVALID_INPUT` /
`INVALID_UNICODE` after character limits and before byte limits.
Exceeded limits SHALL yield `LIMIT_EXCEEDED` / `INPUT_TOO_LARGE` before
source checks or hashing. Limits SHALL be nonnegative integers.

#### Scenario: Invalid metadata clears the identifier
- **WHEN** an untyped adapter receives non-string `record_id`, source
  profile, or secondary mode
- **THEN** it returns `INVALID_INPUT` / `INVALID_METADATA` with no
  `record_id`

#### Scenario: Invalid state and mode are distinct
- **WHEN** an untyped caller supplies password state `yes`, secondary
  mode `UNICODE_UPPER`, or a negative limit in separate calls
- **THEN** the reasons are respectively `INVALID_PASSWORD_STATE`,
  `INVALID_SECONDARY_MODE`, and `INVALID_LIMIT`

#### Scenario: Invalid Unicode is rejected where representable
- **WHEN** an untyped boundary receives an isolated Unicode surrogate
  within the character-count limit
- **THEN** it returns `INVALID_INPUT` / `INVALID_UNICODE`

### Requirement: Distinguish unknown and explicitly absent passwords
After input validation, verification SHALL check source, explicit password
state, then empty stored value, in that order. A confirmed source with
state `false` SHALL yield `NO_PASSWORD_CONFIGURED` /
`EXPLICIT_PASSWORD_NOT_SET`. Empty stored content with state `true` or
`unknown` SHALL yield `INDETERMINATE` / `EMPTY_STORED_VALUE`. An empty
property, unknown state, or authentication flag SHALL NOT imply a stored
SHA-1 digest of the empty password.

#### Scenario: Explicitly unset password
- **WHEN** the source is confirmed and password state is `false`
- **THEN** even an empty candidate and a valid H1 yield
  `NO_PASSWORD_CONFIGURED` / `EXPLICIT_PASSWORD_NOT_SET`

#### Scenario: Empty property is unknown
- **WHEN** the source is confirmed, password state is `unknown`, and the
  stored value is empty
- **THEN** the result is `INDETERMINATE` / `EMPTY_STORED_VALUE`

#### Scenario: Validation precedes password state
- **WHEN** an oversized candidate is supplied with password state `false`
- **THEN** the result is `LIMIT_EXCEEDED` / `INPUT_TOO_LARGE`

#### Scenario: Source check precedes password state
- **WHEN** bounded valid inputs have an unconfirmed source and password
  state `false`
- **THEN** the result is `INDETERMINATE` / `SOURCE_PROFILE_UNCONFIRMED`

### Requirement: Parse stored-password fields without algorithm fallback
Verification SHALL split on literal commas, preserving empty/trailing
fields without trimming. Counts other than two or four SHALL yield
`INVALID_RECORD` / `INVALID_FIELD_COUNT`. Two fields SHALL select unsalted
SHA-1. Four fields SHALL be `H1,H2,algorithmId,salt`; the ID SHALL match
ASCII `[0-9]+`, else `INVALID_RECORD` / `INVALID_ALGORITHM_ID`. Supported
IDs SHALL select their algorithm without fallback to legacy or another ID.

#### Scenario: Extended profiles select their algorithm
- **WHEN** a four-field record has algorithm ID 1, 2, or 3
- **THEN** verification selects SHA-256, SHA-512, or PBKDF2-HMAC-SHA256,
  respectively, with the fourth field as literal salt

#### Scenario: Invalid algorithm identifier
- **WHEN** a four-field value has third field `+1`, an empty string, or
  non-ASCII digits
- **THEN** verification returns `INVALID_RECORD` / `INVALID_ALGORITHM_ID`

#### Scenario: Trailing separator is retained
- **WHEN** a valid two-field value is followed by one comma
- **THEN** verification sees three fields and returns `INVALID_RECORD` /
  `INVALID_FIELD_COUNT`

### Requirement: Normalize decimal IDs and reject unsupported profiles
Four-field IDs SHALL have leading zeros removed, with an all-zero ID
becoming `0`, without bounded-integer conversion of the original text.
Unsalted ID 0 SHALL use the two-field SHA-1 rules.
ID 0 with nonempty salt SHALL yield `UNSUPPORTED_PROFILE` / `NONCANONICAL_LEGACY_RECORD`;
IDs outside 0–3 SHALL yield `UNSUPPORTED_PROFILE` / `UNKNOWN_ALGORITHM_ID`.
Rejections SHALL precede digest decoding and leave profile unset.
Unknown algorithms SHALL NOT fall back to the record's first two fields.

#### Scenario: Leading zeros do not change a supported ID
- **WHEN** algorithm IDs `0001`, `0002`, `0003`, or an ID containing
  thousands of leading zeros before `3` are supplied within input limits
- **THEN** they select IDs 1, 2, and 3 without integer conversion overflow

#### Scenario: Unsalted four-field legacy record
- **WHEN** ID is `0` or `000` and the fourth field is empty
- **THEN** verification produces the same result as for the two-field value

#### Scenario: Four-field legacy record is noncanonical
- **WHEN** a four-field value has algorithm ID `0` or `000` and nonempty salt
- **THEN** the result is `UNSUPPORTED_PROFILE` /
  `NONCANONICAL_LEGACY_RECORD`, even if H1 would match SHA-1

#### Scenario: Unknown algorithm cannot reuse a valid H1
- **WHEN** algorithm ID is `4` or an arbitrarily long nonzero decimal ID
  within the stored-value limit
- **THEN** the result is `UNSUPPORTED_PROFILE` / `UNKNOWN_ALGORITHM_ID`,
  without integer conversion overflow or digest comparison

### Requirement: Preserve literal salt and unsalted legacy semantics
For four fields, salt SHALL be the exact UTF-8 bytes of the fourth field,
including case and whitespace; it SHALL NOT be Base64/hex decoded,
uppercased, or normalized. Algorithm input SHALL be candidate UTF-8 bytes
followed by salt bytes, without a delimiter. Empty salt SHALL be accepted.
The two-field `H1,H2` legacy format SHALL have no salt and SHALL hash only
candidate bytes.

#### Scenario: Salt abc123 is literal text
- **WHEN** candidate `PaSs123!` has salt field `abc123`
- **THEN** the primary algorithm input is the UTF-8 encoding of
  `PaSs123!abc123`, without Base64 decoding `abc123`

#### Scenario: Base64-looking salt and empty salt
- **WHEN** the salt is `YWJjMTIz` or empty
- **THEN** the salt bytes are respectively literal UTF-8 `YWJjMTIz` or
  zero bytes, rather than decoded `abc123` or missing-record errors

#### Scenario: Legacy record has no salt
- **WHEN** candidate `PaSs123!` is checked against a two-field value
- **THEN** the SHA-1 input is exactly `PaSs123!`, with no salt appended

### Requirement: Compute the selected algorithm with fixed parameters
Legacy SHA-1 SHALL use profile `LEGACY_SHA1` and 20 digest bytes; ID 1
SHALL use `SHA256` and 32 bytes; ID 2 SHALL use `SHA512` and 64 bytes.
ID 3 SHALL use profile `PBKDF2_HMAC_SHA256`, HMAC-SHA256, 16,000 iterations,
and 64 derived bytes. PBKDF2's password SHALL be the concatenated candidate
and literal record salt; its separate salt argument SHALL be empty.

#### Scenario: PBKDF2 does not use the record salt as a separate argument
- **WHEN** candidate `PaSs123!` has ID 3 and salt `abc123`
- **THEN** H1 is compared with
  `PBKDF2-HMAC-SHA256(UTF8("PaSs123!abc123"), salt=b"", iterations=16000, dkLen=64)`
  rather than PBKDF2 with password `PaSs123!` and separate salt `abc123`

### Requirement: Bound combined PBKDF2 input before digest decoding
After selecting ID 3 and setting its profile, verification SHALL enforce a
fixed 1,048,576-byte limit on candidate bytes plus literal salt bytes.
Exceeding it SHALL yield `LIMIT_EXCEEDED` / `PBKDF2_INPUT_TOO_LARGE` with
profile `PBKDF2_HMAC_SHA256` before decoding either digest. Raising caller
input limits SHALL NOT raise this limit. Other algorithms SHALL use the
ordinary candidate/stored-value limits without this combined-input check.

#### Scenario: Salt makes an otherwise valid candidate too large
- **WHEN** ID 3 has a 1,048,576-byte candidate and one-byte salt, with
  ordinary input limits satisfied
- **THEN** verification returns `PBKDF2_INPUT_TOO_LARGE` before digest
  decoding, including when the digest fields themselves are malformed

#### Scenario: Exact boundary is allowed
- **WHEN** candidate plus salt is exactly 1,048,576 bytes for ID 3
- **THEN** verification proceeds to digest validation

### Requirement: Validate both digests as canonical Base64
After algorithm selection and the PBKDF2 input check, verification SHALL
decode H1 then H2 as strict standard Base64 and require exact re-encoding
including pad bits. Invalid encoding SHALL yield `INVALID_RECORD` /
`INVALID_BASE64`; a canonical digest of the wrong algorithm-specific
length SHALL yield `INVALID_RECORD` / `INVALID_DIGEST_LENGTH`. Both fields
SHALL be validated before hashing, even when secondary checking is off.

#### Scenario: Malformed H2 cannot be bypassed
- **WHEN** H1 matches the candidate but H2 is `!`, with secondary mode
  `NONE`
- **THEN** verification returns `INVALID_RECORD` / `INVALID_BASE64`
  without reporting a primary match

#### Scenario: Noncanonical pad bits
- **WHEN** the first field is `2jmj7l5rSw0yVb/vlWAYkK/YBWl=`
  and the second is `2jmj7l5rSw0yVb/vlWAYkK/YBwk=`
- **THEN** verification rejects the first field as `INVALID_BASE64`
  even if a permissive decoder would produce the empty-password digest

#### Scenario: Canonical digest with wrong length
- **WHEN** either field decodes to a length other than 20 for legacy,
  32 for ID 1, or 64 for ID 2 or 3
- **THEN** verification returns `INVALID_RECORD` /
  `INVALID_DIGEST_LENGTH`

#### Scenario: Base64 must reproduce the original field
- **WHEN** a field contains whitespace, URL-safe substitutions, invalid
  characters, missing or extra padding, or noncanonical pad bits
- **THEN** verification returns `INVALID_RECORD` / `INVALID_BASE64`

### Requirement: Authorize only by the selected primary digest
Verification SHALL compare the selected algorithm's digest to H1 using a
constant-time comparison for its digest length. H1 alone SHALL determine `MATCH`
/ `PRIMARY_DIGEST_MATCH` or `NO_MATCH` / `PRIMARY_DIGEST_MISMATCH`.
H2 SHALL NOT authorize or override H1. An unavailable hash SHALL yield
`INDETERMINATE` / `HASH_UNAVAILABLE`, the selected profile, and no match
assertions. Whether the user may log in SHALL remain a separate
`InfoBaseUser` and gateway policy decision.

#### Scenario: Supplied synthetic demo
- **WHEN** the confirmed synthetic stored value is
  `IaYx2h3Z5OS8l6IvFucwUQxq2E0=,pfQAOj19NcDRSmGz4CwWTv6dRSk=`
  and the candidate is `PaSs123!`
- **THEN** the result is `MATCH` / `PRIMARY_DIGEST_MATCH`

#### Scenario: Uppercase variant cannot log in
- **WHEN** the same synthetic value is checked with `PASS123!` and
  `ASCII_UPPER_DIAGNOSTIC`
- **THEN** the result is `NO_MATCH`, even though the H2 comparison matches

#### Scenario: Explicit SHA-1 of an empty candidate
- **WHEN** the confirmed value is
  `2jmj7l5rSw0yVb/vlWAYkK/YBwk=,2jmj7l5rSw0yVb/vlWAYkK/YBwk=`,
  password state is `true` or `unknown`, and the candidate is empty
- **THEN** the result is `MATCH`, while a nonempty candidate yields
  `NO_MATCH`

### Requirement: Keep secondary checking diagnostic and ASCII-only
`NONE` SHALL leave `uppercase_match` unset and consistency `not_checked`.
`ASCII_UPPER_DIAGNOSTIC` SHALL compare the selected digest of uppercase
ASCII candidate bytes plus unchanged salt to H2 in constant time (map
only `a`–`z` to `A`–`Z`). Consistency SHALL be `not_established` unless H1
matches and H2 was compared, then `consistent` or `inconsistent`.
H2 SHALL NOT alter H1's result. Non-ASCII H2 checks SHALL be skipped.

#### Scenario: Both synthetic digests agree
- **WHEN** the supplied demo is checked with `PaSs123!` and
  `ASCII_UPPER_DIAGNOSTIC`
- **THEN** `primary_match` and `uppercase_match` are true and
  `secondary_consistency` is `consistent`

#### Scenario: Inconsistent H2 does not reject H1
- **WHEN** the demo's H2 is replaced by the canonical empty-password
  digest and the original candidate is checked with
  `ASCII_UPPER_DIAGNOSTIC`
- **THEN** the result is `MATCH`, `uppercase_match` is false, and
  `secondary_consistency` is `inconsistent`

#### Scenario: Non-ASCII secondary comparison is skipped
- **WHEN** a non-ASCII candidate is checked with `ASCII_UPPER_DIAGNOSTIC`
- **THEN** `uppercase_match` is unset, consistency is `not_established`,
  and H1 is still checked against the exact UTF-8 candidate followed by
  unchanged salt when present

#### Scenario: H2 match without H1 match proves no consistency
- **WHEN** H1 mismatches but the ASCII diagnostic comparison matches H2
- **THEN** the result is `NO_MATCH`, `uppercase_match` is true, and
  `secondary_consistency` remains `not_established`

#### Scenario: Uppercase diagnostics preserve salt in extended records
- **WHEN** candidate `PaSs123!`, salt `abc123`, and
  `ASCII_UPPER_DIAGNOSTIC` are used with ID 1, 2, or 3
- **THEN** the H2 algorithm input is UTF-8 `PASS123!abc123`, preserving
  the salt's lowercase letters; H1 still decides the result

#### Scenario: Non-ASCII salt does not disable ASCII diagnostics
- **WHEN** the candidate is ASCII `PaSs123!` but salt is `ёabc123`
- **THEN** the H2 diagnostic still runs on UTF-8 `PASS123!ёabc123`,
  preserving the salt exactly

### Requirement: Return typed verification outcomes without credentials
Results SHALL carry status, reason, profile, optional non-secret `record_id`,
`primary_match`, `uppercase_match`, `secondary_consistency` and `verified` (true
for `MATCH`, false for `NO_MATCH`, otherwise unset). All eight statuses and design
reason codes SHALL remain distinct. Results, `Debug` and errors SHALL exclude
passwords and stored hashes. Verification SHALL perform no I/O or user/password
record writes.

#### Scenario: Operator-enabled sensitive diagnostics
- **WHEN** the gateway needs the stored value for operator-enabled sensitive
  diagnostics
- **THEN** an explicitly named sensitive diagnostic getter may expose it to the
  gateway

#### Scenario: Failure is distinct from a password mismatch
- **WHEN** H2 is malformed, the source is unconfirmed, or a profile is
  unsupported
- **THEN** `verified` and both match fields are unset, rather than false,
  and the typed status and reason identify the respective failure

#### Scenario: Early return has no match assertions
- **WHEN** verification returns before primary comparison
- **THEN** match fields are unset and consistency is `not_checked`;
  profile is unset until a supported algorithm is selected, then identifies
  that algorithm even for digest errors or the PBKDF2 input limit

#### Scenario: Credential material stays private
- **WHEN** the supplied demo is verified and its result, `UserData`, and
  any error are formatted for diagnostics
- **THEN** none exposes `PaSs123!`, the stored value, or either stored hash

#### Scenario: Caller identifier is retained safely
- **WHEN** a caller supplies non-secret `record_id` `synthetic-user-1`
- **THEN** the result retains that identifier without deriving an
  identifier from the password or hashes

### Requirement: Authorize measured information-register programmatic fields
For recognized independent information registers with complete
dimensions/resources and known write mode and periodicity, the SDK SHALL map
verified declared dimensions/resources to owner Read and Period only for measured
Day periodicity. UI View/Edit and attribute defaults SHALL NOT substitute for
Read. Foreign fields, unknown declarations, incomplete owners and unmeasured
standard fields SHALL fail closed. Complete-role, explicit member Read,
role-union, selected-principal and RLS rules apply.

#### Scenario: Owner Read without attribute defaults
- **WHEN** a selected user's loaded role grants register Read with either value of attribute defaults
- **THEN** verified dimension/resource reads and a Day-periodic register's Period pass

#### Scenario: Defaults do not grant owner Read
- **WHEN** no selected role grants register Read, even with attribute defaults enabled
- **THEN** all these field reads fail

#### Scenario: Unknown register field shape
- **WHEN** the field belongs elsewhere, collections or declarations are incomplete, or Period is requested outside the measured Day periodicity
- **THEN** the field check refuses rather than authorizing by owner Read alone

### Requirement: Authorize measured document programmatic fields
For recognized documents with complete own attributes and recognized settings, the
SDK SHALL map the reference and own attributes of verified nonempty declared types
to object Read independently of UI View/Edit and attribute defaults. Explicit
member Read, complete-role and role-union rules SHALL apply. Unknown standard
fields, foreign attributes, unsupported tabular sections and unverified
composition SHALL fail closed. Ordinary query and RLS enforcement SHALL apply.

#### Scenario: Document reference and own field are readable
- **WHEN** the selected role grants document Read with defaults disabled or enabled
- **THEN** its verified reference and own declared field pass programmatic field checks

#### Scenario: Document owner Read is absent
- **WHEN** the selected user's roles do not grant document Read
- **THEN** defaults and UI rights do not authorize reference or own-field reads

#### Scenario: Unsupported document membership
- **WHEN** the requested attribute is foreign, the owner is incomplete or the path is a tabular section
- **THEN** the field check refuses explicitly before SQL

### Requirement: Recognize a complete extension role with no rights subobject
For an indexed extension role without a declared rights resource, database
fallback SHALL return complete empty rights only if the complete measured native
Role descriptor matches the role ID and explicitly declares no rights subobject.
This grants no object rights, templates or defaults. Unknown or unavailable
descriptors SHALL remain unreadable. Declared resources SHALL use the existing
decoder; unavailable or malformed resources SHALL NOT yield empty rights.

#### Scenario: Measured role without a rights subobject
- **WHEN** the extension carries the preserved native descriptor of `ДемоПроф_ОбщиеПрава` and its index declares no `<guid>.0`
- **THEN** its loaded rights are complete and empty without granting an additional permission

#### Scenario: Descriptor promises rights or has an unknown form
- **WHEN** the rights resource is absent but the descriptor declares a rights subobject, is incomplete, belongs to another identity or uses an unmeasured form
- **THEN** the role's rights remain unreadable

#### Scenario: Declared rights resource is missing or corrupt
- **WHEN** the index declares `<guid>.0` but its content is unavailable or malformed
- **THEN** the fallback retains its existing failure or unread result and does not substitute empty rights

### Requirement: Decode measured user data-separation bindings
The SDK SHALL expose an optional complete ordered list of string data-separation bindings for the measured native user-record layout. Known empty and unknown SHALL remain distinct. Unsupported layouts, unsupported binding values, duplicate names or inconsistent binding counts SHALL yield unknown bindings without discarding otherwise valid user identity and roles. Password fields SHALL NOT be exposed.

#### Scenario: Known empty bindings
- **WHEN** a measured-layout user record has zero bindings
- **THEN** bindings are known and empty

#### Scenario: Known string binding
- **WHEN** a measured-layout record contains a named string separator value
- **THEN** the complete binding name and value are retained

#### Scenario: Unsupported or incomplete bindings
- **WHEN** the record layout, a binding value or its count cannot be validated
- **THEN** bindings are unknown rather than empty or partial

#### Scenario: Historical native-readable layouts
- **WHEN** a record has the verified base length 31, 32 or 37 with consistent optional-field count and suffix kinds
- **THEN** the SDK retains the complete bindings using the same binding position as the measured current layout
- **AND** an inconsistent optional-field count or suffix remains unknown

#### Scenario: Extended native record
- **WHEN** a complete measured SHA-256 or SHA-512 user record carries an extended suffix and a valid separator block
- **THEN** the SDK retains the complete ordered string bindings, including a known empty list
- **AND** an unsupported suffix, mismatched count or damaged field leaves bindings unknown

### Requirement: Resolve metadata right structure before grant evaluation
The SDK SHALL resolve known bilingual case-insensitive right names and acquired catalog owner identities independently of role grants or privileged mode. Supported owner Read/View and Code/Description Read/View targets SHALL distinguish Applicable and NotApplicable. Valid standard Read SHALL be NotApplicable. Empty or unknown standard paths, unknown owners, unsupported kinds/rights and missing acquired standard settings SHALL return explicit errors and SHALL NOT become granted or inapplicable.

#### Scenario: Valid standard Read
- **WHEN** a catalog Code or Description with acquired positive configured length is resolved for Read
- **THEN** resolution succeeds with NotApplicable without reading role grants

#### Scenario: Privileged caller validates structure
- **WHEN** a caller intends to bypass grants but supplies an unknown right or empty or unknown path
- **THEN** resolution fails before any bypass decision

#### Scenario: Unsupported metadata
- **WHEN** the owner kind or required standard declaration is unsupported or absent
- **THEN** resolution fails explicitly rather than guessing applicability

### Requirement: Evaluate cached metadata rights per complete role
For applicable resolved targets, AccessStore SHALL evaluate only acquired rights
and require complete readable rights for every requested role. Owner Read/View
SHALL use the RoleRights object rule. AccessRight SHALL gate standard View on the
owner per role, then use the exact member pair and explicit right or attribute
default. Only whole-role results SHALL be ORed. Metadata rights evaluation SHALL
remain separate from SQL/RLS authorization.

#### Scenario: Independent child verification
- **WHEN** VerifyAccessRights checks an explicit child View grant with independent
  child rights enabled and attribute defaults disabled
- **THEN** the separate verification evaluator may accept it despite owner View
  refusal. Unmeasured independent/default combinations without a proven member
  result fail explicitly.

#### Scenario: Split parent and child grants
- **WHEN** one role grants owner View but refuses Code View and another grants Code View but refuses owner View
- **THEN** Code View is refused

#### Scenario: Complete second role
- **WHEN** another role grants both owner View and Code View
- **THEN** Code View is granted

#### Scenario: Explicit refusal overrides defaults
- **WHEN** a role grants owner View and attribute defaults but explicitly refuses Description View
- **THEN** that role refuses Description View while a missing Code entry follows the attribute default

#### Scenario: Missing role data
- **WHEN** any requested role is missing or unreadable even if another role grants
- **THEN** evaluation fails explicitly

#### Scenario: Inapplicable target is not a denial
- **WHEN** role evaluation is requested for NotApplicable
- **THEN** evaluation fails explicitly and returns no boolean

#### Scenario: Independent child differs between operators
- **WHEN** a role refuses owner View, explicitly grants Code View, enables independent child rights and disables attribute defaults
- **THEN** metadata_right refuses Code View but metadata_right_for_verification grants it

### Requirement: Preserve direct restriction parameter origin
Bound query compilation SHALL identify an absent direct parameter token inside an access restriction as a missing session parameter, preserving its exact name through the existing diagnostic. Ordinary query parameters SHALL retain their existing classification. Query parameter values SHALL NOT satisfy restriction parameters.

#### Scenario: Direct restriction parameter absent
- **WHEN** a bound access predicate reads an absent direct session parameter
- **THEN** compilation returns the existing structured missing-session-parameter diagnostic with its name

#### Scenario: Session value supplied
- **WHEN** the host retries compilation with that session parameter value
- **THEN** the predicate compiles using that value

#### Scenario: Ordinary query parameter absent
- **WHEN** an ordinary query reads an absent parameter
- **THEN** the diagnostic remains an ordinary missing query parameter

#### Scenario: Query value has the same name
- **WHEN** only a query parameter has the restriction parameter name
- **THEN** it does not satisfy the restriction and the missing session parameter is still reported

### Requirement: Resolve acquired Document rights targets
The SDK SHALL resolve acquired Document owner and Number/Date Read/View regardless
of grants or privileged mode. An additive owner-bound ordinary-attribute resolver
SHALL require complete membership and a unique acquired child descriptor. Owner
Read/View and child View are Applicable; valid child Read is NotApplicable.
Standard aliases SHALL be bilingual and case-insensitive. Other kinds and rights
retain existing behavior.

#### Scenario: Unresolved document rights target
- **WHEN** an owner, right or path is unknown, an attribute is foreign,
  descriptions are incomplete or ambiguous, the shape is unsupported, or Number
  settings are unknown or zero-length
- **THEN** resolution returns an explicit structural error without guessing grants
  or applicability

#### Scenario: Valid ordinary attribute Read
- **WHEN** a Document attribute belongs to its complete acquired own-attribute list and has a unique acquired descriptor
- **THEN** resolving Read succeeds with NotApplicable independently of role grants

#### Scenario: Validate before privilege policy
- **WHEN** a caller supplies a foreign or nonmember attribute UUID, unknown path or incomplete descriptor while planning a privileged bypass
- **THEN** structural resolution fails before bypass is possible

#### Scenario: Standard aliases
- **WHEN** an acquired Document with positive Number length is checked through Number/Номер or Date/Дата in a different case
- **THEN** the corresponding standard target is identical

### Requirement: Evaluate retained Document child role profiles
The cached role evaluator SHALL use exact compiled standard member pairs and
ordinary-attribute rights object UUIDs. AccessRight child View SHALL require owner
View in the same role before explicit child or attribute-default evaluation. All
requested roles SHALL have complete readable rights; only whole-role results are
combined. Existing unsupported Catalog combinations and SQL/RLS authorization
SHALL remain unchanged.

#### Scenario: Document verification with refused owner View
- **WHEN** Document VerifyAccessRights evaluates independent child rights with
  owner View refused
- **THEN** with defaults off an explicit child grant passes; with defaults on an
  absent-child grant passes. Explicit refusal overrides defaults in supported
  profiles. With defaults on and an explicit child record, the result remains
  unsupported until measured.

#### Scenario: Explicit refusal overrides enabled defaults
- **WHEN** owner View and attribute defaults are enabled but Number View is explicitly refused
- **THEN** that role refuses Number View

#### Scenario: Independent default verification
- **WHEN** Document owner View is refused, child rights are independent, defaults are enabled and the child has no explicit entry
- **THEN** AccessRight refuses and VerifyAccessRights accepts child View

#### Scenario: Ordinary attribute own identity
- **WHEN** an ordinary Document attribute is evaluated
- **THEN** its explicit right is obtained from its own acquired UUID rights object with an empty member path

#### Scenario: Missing role remains an error
- **WHEN** one requested role is missing despite another granting the target
- **THEN** cached evaluation fails explicitly

### Requirement: Authorize a tabular section's owner reference
For a verified document or catalog tabular section, the field checker SHALL
map its standard reference to the existing owner-reference Read check.
The section SHALL belong to the owner's complete Config section collection
and have an unambiguous descriptor and DBNames VT entry. Loaded-role and
role-union checks, explicit section Read refusals, and query RLS SHALL
remain effective.

#### Scenario: Read the invoice reference from its rows
- **WHEN** a user with document Read selects `УникальныйИдентификатор(Ссылка)`
  and `ПредставлениеСсылки(Ссылка)` from `Документ.ПриходнаяНакладная.Запасы`
- **THEN** the verified owner reference passes field authorization and
  the query executes through normal compilation and RLS

#### Scenario: Owner or section Read is refused
- **WHEN** no loaded role grants the owner reference and permits the section
- **THEN** the query fails with permission denied before database execution

#### Scenario: Unknown section or unsupported field
- **WHEN** the section is unresolved, foreign or ambiguous, or the field
  is not a verified owner reference
- **THEN** the checker does not authorize it through the owner-reference rule

### Requirement: Resolve custom fields within their tabular section
For a verified document or catalog section, custom field ownership SHALL
use the section's complete Config attribute collection and the loaded field
GUID and declaration, rather than the owner's flat field-name lookup.
Foreign fields, incomplete collections and ambiguous declarations SHALL
fail closed. Names repeated in other sections SHALL not change ownership.

#### Scenario: Read an invoice item
- **WHEN** a query reads `Номенклатура` from `Документ.ПриходнаяНакладная.Запасы`
- **THEN** its GUID is verified against `Запасы` and the query reaches the
  ordinary per-user rights and RLS checks

#### Scenario: A field from a neighboring section is forged
- **WHEN** a field GUID is absent from the selected section's known collection
- **THEN** the request is refused even when that field belongs to the same document

### Requirement: Authorize verified tabular section fields
Verified custom fields and the standard row number SHALL use owner Read
with complete role loading and role union. Explicit section and custom-field Read
refusals SHALL be honored for direct GUID entries and exact member paths.
Ambiguous paths and unsupported child restrictions SHALL fail closed.
UI rights and attribute defaults SHALL not replace owner Read. Existing
query RLS enforcement SHALL remain in effect.

#### Scenario: Read known section fields
- **WHEN** a loaded role grants owner Read and does not refuse the section
  or its verified fields
- **THEN** reference, row number and known custom fields pass field checks

#### Scenario: A section attribute is refused
- **WHEN** the selected roles do not jointly provide a complete owner,
  section and field Read grant
- **THEN** projection, filtering and sorting on that attribute fail before SQL

### Requirement: Decode the measured extended v8users password suffix
For the measured extended record shapes, the decoder SHALL combine H1/H2
with the explicit algorithm ID and literal salt in the six-field suffix
after the counted optional string block. It SHALL validate the complete
shape and counters, keep the value private and never infer an algorithm
from digest length or fall back to legacy backup fields. Incomplete or
unknown extended shapes SHALL not authenticate.

#### Scenario: Native SHA-256 record
- **WHEN** the user record has the measured five-string optional block,
  suffix algorithm 1 and a salt string
- **THEN** verification uses SHA-256 over the candidate plus that literal
  salt, including when the salt text looks like Base64

#### Scenario: Native SHA-512 record shape
- **WHEN** the record has the measured two-string optional block and
  suffix algorithm 2
- **THEN** H1/H2, ID 2 and its literal salt are passed to the existing
  SHA-512 verifier without using legacy backup digests

#### Scenario: Malformed extended record
- **WHEN** optional counts, field types, suffix length or fixed flags are
  inconsistent, or the algorithm is unsupported
- **THEN** login fails with the ordinary authentication refusal

### Requirement: Explain unavailable user password records
UserData SHALL expose a fixed diagnostic code for unavailable stored values, distinguishing absent or empty slots, legacy layout, extended header, bindings, optional block and suffix failures. Codes SHALL contain no record values. Verification SHALL retain its existing precedence and outcomes.

#### Scenario: Empty slots
- **WHEN** both password slots are empty
- **THEN** the diagnostic identifies empty slots and verification still reports an unconfirmed source

#### Scenario: Known layout
- **WHEN** the stored value was extracted
- **THEN** no decoding failure code is available

### Requirement: Decode the three-string SHA-1 user record
After validated separator bindings the decoder SHALL accept three optional strings followed by the six-field suffix only for literal algorithm 0 and empty salt. It SHALL preserve separation bindings and use the original primary and secondary slots. Optional strings SHALL never authenticate.

#### Scenario: Forty-field SHA-1 record
- **WHEN** a record has no separator bindings, three optional strings and the valid unsalted ID 0 suffix
- **THEN** the decoder reports known empty bindings and verifies the primary SHA-1 digest

#### Scenario: Unsupported three-string layout
- **WHEN** a three-string record has another algorithm, nonempty salt, invalid flags or inconsistent field types or counts
- **THEN** verification fails closed and bindings remain unknown
