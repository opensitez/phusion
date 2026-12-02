use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ─── Source Location ─────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SourceLocation {
    pub file: String,
    pub start_line: u32,
    pub start_col: u32,
    pub end_line: u32,
    pub end_col: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preserve_key_case: bool,
}

impl SourceLocation {
    pub fn new(file: &str, start_line: u32, start_col: u32, end_line: u32, end_col: u32) -> Self {
        Self {
            file: file.to_string(),
            start_line,
            start_col,
            end_line,
            end_col,
            preserve_key_case: false,
        }
    }

    pub fn synthetic(file: &str) -> Self {
        Self {
            file: file.to_string(),
            start_line: 0,
            start_col: 0,
            end_line: 0,
            end_col: 0,
            preserve_key_case: false,
        }
    }

    pub(crate) fn identifier_key(&self, name: &str) -> String {
        if self.preserve_key_case {
            name.to_owned()
        } else {
            name.to_ascii_uppercase()
        }
    }
}

// ─── Operators ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum BinaryOperator {
    Assign,
    Add,
    Sub,
    Mul,
    Div,
    IntDiv,
    Mod,
    Pow,
    Concat,
    Eq,
    Neq,
    Identical,
    NotIdentical,
    Lt,
    Lte,
    Gt,
    Gte,
    Is,
    IsNot,
    And,
    Or,
    Xor,
    Eqv,
    Imp,
    Elvis,
    Contains,
    NotContains,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum UnaryOperator {
    Neg,
    Pos,
    Not,
    PreIncrement,
    PreDecrement,
    PostIncrement,
    PostDecrement,
}

// ─── Path Segments & Interpolation ───────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum PathSegment {
    Field(String),
    Index(Box<Expression>),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum InterpolatedPart {
    Literal(String),
    Expr(Box<Expression>),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Argument {
    Positional(Expression),
    Named { name: String, value: Expression },
}

// ─── Expressions ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Expression {
    StringLiteral {
        value: String,
        loc: SourceLocation,
    },
    NumberLiteral {
        value: f64,
        loc: SourceLocation,
    },
    BoolLiteral {
        value: bool,
        loc: SourceLocation,
    },
    NullLiteral {
        loc: SourceLocation,
    },
    Variable {
        scope: Option<String>,
        name: String,
        path: Vec<PathSegment>,
        loc: SourceLocation,
    },
    BinaryOp {
        op: BinaryOperator,
        lhs: Box<Expression>,
        rhs: Box<Expression>,
        loc: SourceLocation,
    },
    UnaryOp {
        op: UnaryOperator,
        expr: Box<Expression>,
        loc: SourceLocation,
    },
    FunctionCall {
        name: String,
        args: Vec<Argument>,
        loc: SourceLocation,
    },
    StaticMethodCall {
        class_name: String,
        method: String,
        args: Vec<Argument>,
        loc: SourceLocation,
    },
    StaticFieldAccess {
        class_name: String,
        field: String,
        loc: SourceLocation,
    },
    MethodCall {
        object: Box<Expression>,
        method: String,
        args: Vec<Argument>,
        #[serde(default)]
        null_safe: bool,
        loc: SourceLocation,
    },
    /// Call a computed callable: `a[1]()`, `make()()`, `(f)(x)`.
    Invoke {
        callee: Box<Expression>,
        args: Vec<Argument>,
        loc: SourceLocation,
    },
    FieldAccess {
        object: Box<Expression>,
        field: String,
        #[serde(default)]
        null_safe: bool,
        loc: SourceLocation,
    },
    Subscript {
        base: Box<Expression>,
        index: Box<Expression>,
        loc: SourceLocation,
    },
    ArrayLiteral {
        elements: Vec<Expression>,
        loc: SourceLocation,
    },
    StructLiteral {
        entries: Vec<(Expression, Expression)>,
        loc: SourceLocation,
    },
    Ternary {
        cond: Box<Expression>,
        then_expr: Box<Expression>,
        else_expr: Box<Expression>,
        loc: SourceLocation,
    },
    Interpolated {
        parts: Vec<InterpolatedPart>,
        loc: SourceLocation,
    },
    New {
        class_name: String,
        #[serde(default)]
        dynamic_name: Option<Box<Expression>>,
        args: Vec<Argument>,
        loc: SourceLocation,
    },
    /// Lucee inline component: `new component [extends=...] { function ...; }`
    InlineComponent {
        extends: Option<String>,
        implements: Vec<String>,
        properties: Vec<PropertyDecl>,
        init_body: Vec<Statement>,
        functions: Vec<Statement>,
        #[serde(default)]
        accessors: bool,
        #[serde(default)]
        hint: Option<String>,
        #[serde(default)]
        display_name: Option<String>,
        #[serde(default)]
        output: Option<bool>,
        #[serde(default)]
        extra: BTreeMap<String, String>,
        #[serde(default)]
        static_body: Vec<Statement>,
        loc: SourceLocation,
    },
    /// Script anonymous function / closure: `function(a, b) { ... }`
    Closure {
        args: Vec<ArgumentDecl>,
        body: Vec<Statement>,
        loc: SourceLocation,
    },
}

impl Expression {
    pub fn loc(&self) -> &SourceLocation {
        match self {
            Expression::StringLiteral { loc, .. } => loc,
            Expression::NumberLiteral { loc, .. } => loc,
            Expression::BoolLiteral { loc, .. } => loc,
            Expression::NullLiteral { loc } => loc,
            Expression::Variable { loc, .. } => loc,
            Expression::BinaryOp { loc, .. } => loc,
            Expression::UnaryOp { loc, .. } => loc,
            Expression::FunctionCall { loc, .. } => loc,
            Expression::StaticMethodCall { loc, .. } => loc,
            Expression::StaticFieldAccess { loc, .. } => loc,
            Expression::MethodCall { loc, .. } => loc,
            Expression::Invoke { loc, .. } => loc,
            Expression::FieldAccess { loc, .. } => loc,
            Expression::Subscript { loc, .. } => loc,
            Expression::ArrayLiteral { loc, .. } => loc,
            Expression::StructLiteral { loc, .. } => loc,
            Expression::Ternary { loc, .. } => loc,
            Expression::Interpolated { loc, .. } => loc,
            Expression::New { loc, .. } => loc,
            Expression::InlineComponent { loc, .. } => loc,
            Expression::Closure { loc, .. } => loc,
        }
    }
}

// ─── Loop Kinds ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum QueryLoopSource {
    Named(String),
    Value(Expression),
    InterpolatedName(Expression),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum LoopKind {
    Index {
        var: String,
        from: Expression,
        to: Expression,
        step: Option<Expression>,
    },
    List {
        var: String,
        #[serde(default)]
        index_var: Option<String>,
        list: Expression,
        delim: Option<Expression>,
    },
    Array {
        /// Element variable (`item` / legacy `index`).
        var: String,
        /// Optional one-based position variable when both `index` and `item` are set.
        index_var: Option<String>,
        array: Expression,
    },
    /// `<cfloop collection="#s#" item="key">` — iterates struct/collection keys.
    Collection {
        item: String,
        #[serde(default)]
        value: Option<String>,
        collection: Expression,
    },
    Times { count: Expression },
    File {
        var: String,
        index_var: Option<String>,
        path: Expression,
        start_line: Option<Expression>,
        end_line: Option<Expression>,
        characters: Option<Expression>,
        charset: Option<Expression>,
    },
    Query {
        source: QueryLoopSource,
        start_row: Option<Expression>,
        end_row: Option<Expression>,
        #[serde(default)]
        max_rows: Option<Expression>,
        #[serde(default)]
        group: Option<String>,
        #[serde(default)]
        group_case_sensitive: Option<Expression>,
    },
    Condition {
        cond: Expression,
    },
    /// Script `do { ... } while (cond);`
    DoWhile {
        cond: Expression,
    },
    /// CFScript `for` with a predicate and update evaluated separately.
    ScriptFor {
        var: Option<String>,
        init: Option<Expression>,
        cond: Option<Expression>,
        /// Update expression or the right side of an update assignment.
        step_value: Option<Expression>,
        #[serde(default)]
        step_target: Option<Expression>,
        #[serde(default)]
        direct_step: bool,
    },
}

// ─── Access Modifiers & Action Enums ─────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum AccessModifier {
    Public,
    Private,
    Protected,
    Remote,
    /// CFML `access="package"` — emitted as PHP public with a marker comment.
    Package,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum TransactionAction {
    Begin,
    Commit,
    Rollback,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ProcParamType {
    In,
    Out,
    InOut,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProcParamNode {
    pub cf_type: ProcParamType,
    pub value: Option<Expression>,
    pub variable: Option<String>,
    pub cf_sql_type: String,
    pub null: bool,
    pub db_varname: Option<String>,
    pub max_length: Option<Expression>,
    pub scale: Option<Expression>,
    pub loc: SourceLocation,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProcResultNode {
    pub name: String,
    pub result_set: Option<i32>,
    pub max_rows: Option<Expression>,
    pub loc: SourceLocation,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ZipParamNode {
    pub source: Option<Expression>,
    pub entry_path: Option<Expression>,
    pub content: Option<Expression>,
    pub recurse: bool,
    pub filter: Option<Expression>,
    pub loc: SourceLocation,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum FileAction {
    Read,
    Write,
    Append,
    Delete,
    Move,
    Copy,
    Upload,
    UploadAll,
    Rename,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum DirectoryAction {
    List,
    Create,
    Delete,
    Rename,
}

// ─── Supporting Structs ───────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ArgumentDecl {
    pub name: String,
    pub type_hint: Option<String>,
    pub required: bool,
    pub default: Option<Expression>,
    pub hint: Option<String>,
    /// Extra attrs (`restargsource`, WireBox hints, …) for getComponentMetadata.
    #[serde(default)]
    pub extra: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PropertyDecl {
    pub name: String,
    pub type_hint: Option<String>,
    pub default: Option<Expression>,
    pub hint: Option<String>,
    /// `getter="true|false"` on the property; `None` = inherit component `accessors`.
    pub getter: Option<bool>,
    /// `setter="true|false"` on the property; `None` = inherit component `accessors`.
    pub setter: Option<bool>,
    /// `required="true"` on the property (metadata only).
    #[serde(default)]
    pub required: bool,
    /// Extra attrs (`inject`, `singleton`, …) preserved for WireBox / frameworks.
    #[serde(default)]
    pub extra: BTreeMap<String, String>,
    pub loc: SourceLocation,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ElseIf {
    pub condition: Expression,
    pub body: Vec<Statement>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SwitchCase {
    /// One or more case match values (`case 1: case 2: …` → multiple values, one body).
    pub values: Vec<Expression>,
    /// Tag cases match a list of strings. Script cases compare expression values.
    #[serde(default)]
    pub delimiters: Option<Expression>,
    pub body: Vec<Statement>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CatchClause {
    pub cf_type: String,
    pub var_name: String,
    pub body: Vec<Statement>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct QueryParamNode {
    pub value: Expression,
    pub cf_sql_type: String,
    pub null: bool,
    pub list: bool,
    pub separator: Option<String>,
    pub max_length: Option<Expression>,
    pub scale: Option<Expression>,
    pub loc: SourceLocation,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum QueryBodyNode {
    SqlLiteral(String),
    SqlExpression(Expression),
    Control(Statement),
    QueryParam(QueryParamNode),
    Conditional {
        branches: Vec<(Expression, Vec<QueryBodyNode>)>,
        otherwise: Vec<QueryBodyNode>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HttpParamNode {
    pub param_type: String,
    pub name: Option<String>,
    pub value: Expression,
    pub loc: SourceLocation,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MailParamNode {
    pub name: Option<Expression>,
    pub value: Option<Expression>,
    pub file: Option<Expression>,
    pub loc: SourceLocation,
}

// ─── Statements ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Statement {
    Set {
        target: Expression,
        value: Expression,
        loc: SourceLocation,
    },
    SetChain {
        targets: Vec<Expression>,
        value: Expression,
        loc: SourceLocation,
    },
    Param {
        name: String,
        /// When the name attribute is dynamic (e.g. `name="#targetName#"`).
        name_expr: Option<Expression>,
        type_hint: Option<String>,
        default: Option<Expression>,
        required: bool,
        min: Option<Expression>,
        max: Option<Expression>,
        /// `<cfargument hint="…">` (component metadata only).
        #[serde(default)]
        hint: Option<String>,
        /// Extra attrs on `<cfargument>` / `<cfparam>` (e.g. `restArgSource`).
        #[serde(default)]
        extra: BTreeMap<String, String>,
        loc: SourceLocation,
    },
    Output {
        body: Vec<TemplateNode>,
        /// `<cfoutput query="q">` — iterate query rows while emitting.
        #[serde(default)]
        query: Option<String>,
        /// A query object or name evaluated from an interpolated attribute.
        #[serde(default)]
        query_expr: Option<Expression>,
        /// Adjacent-group column name (`group="region"`).
        #[serde(default)]
        group: Option<String>,
        #[serde(default)]
        group_case_sensitive: Option<Expression>,
        #[serde(default)]
        start_row: Option<Expression>,
        #[serde(default)]
        max_rows: Option<Expression>,
        loc: SourceLocation,
    },
    If {
        condition: Expression,
        consequent: Vec<Statement>,
        alternates: Vec<ElseIf>,
        else_body: Option<Vec<Statement>>,
        loc: SourceLocation,
    },
    /// CFScript `switch` / lowered `<cfswitch>` — emitted as native PHP switch.
    Switch {
        discriminant: Expression,
        cases: Vec<SwitchCase>,
        default: Option<Vec<Statement>>,
        loc: SourceLocation,
    },
    Loop {
        kind: LoopKind,
        body: Vec<Statement>,
        #[serde(default)]
        label: Option<String>,
        loc: SourceLocation,
    },
    Break {
        #[serde(default)]
        label: Option<String>,
        loc: SourceLocation,
    },
    Continue {
        #[serde(default)]
        label: Option<String>,
        loc: SourceLocation,
    },
    Retry {
        loc: SourceLocation,
    },
    Return {
        value: Option<Expression>,
        loc: SourceLocation,
    },
    FunctionDecl {
        name: String,
        access: AccessModifier,
        return_type: Option<String>,
        output: bool,
        args: Vec<ArgumentDecl>,
        body: Vec<Statement>,
        /// `hint="…"` (component metadata only).
        #[serde(default)]
        hint: Option<String>,
        /// `displayname="…"` (component metadata only).
        #[serde(default)]
        display_name: Option<String>,
        /// `roles="a,b"` — required roles for the method (metadata + future auth).
        #[serde(default)]
        roles: Option<String>,
        /// `static` modifier (script) → PHP static method.
        #[serde(default)]
        is_static: bool,
        /// `final` / `abstract` → PHP keywords.
        #[serde(default)]
        is_final: bool,
        #[serde(default)]
        is_abstract: bool,
        /// `async` modifier (preserved for meta; no async runtime yet).
        #[serde(default)]
        is_async: bool,
        /// Extra attrs: `httpmethod`, `restpath`, `returnformat`, `produces`, WireBox, …
        #[serde(default)]
        extra: BTreeMap<String, String>,
        loc: SourceLocation,
    },
    ComponentDecl {
        name: String,
        extends: Option<String>,
        implements: Vec<String>,
        hint: Option<String>,
        display_name: Option<String>,
        properties: Vec<PropertyDecl>,
        /// Pseudo-constructor body: top-level statements inside cfcomponent (not functions).
        init_body: Vec<Statement>,
        functions: Vec<Statement>,
        /// `static { … }` once-per-type initializer body.
        #[serde(default)]
        static_body: Vec<Statement>,
        /// `accessors="true"` on the component → auto getX/setX for every property.
        accessors: bool,
        /// Component-level `output=` default for methods that omit it.
        #[serde(default)]
        output: Option<bool>,
        /// Extra attrs: `rest`, `restpath`, `singleton`, `persistent`, …
        #[serde(default)]
        extra: BTreeMap<String, String>,
        loc: SourceLocation,
    },
    /// `<cfinterface>` / script `interface { }` — function stubs only.
    InterfaceDecl {
        name: String,
        extends: Vec<String>,
        functions: Vec<Statement>,
        #[serde(default)]
        hint: Option<String>,
        #[serde(default)]
        display_name: Option<String>,
        #[serde(default)]
        extra: BTreeMap<String, String>,
        loc: SourceLocation,
    },
    /// Script `static { … }` (folded into ComponentDecl.static_body when inside a CFC).
    StaticBlock {
        body: Vec<Statement>,
        loc: SourceLocation,
    },
    /// `<cfproperty>` / script `property` (component body only; folded into ComponentDecl).
    Property {
        name: String,
        type_hint: Option<String>,
        default: Option<Expression>,
        getter: Option<bool>,
        setter: Option<bool>,
        hint: Option<String>,
        #[serde(default)]
        required: bool,
        #[serde(default)]
        extra: BTreeMap<String, String>,
        loc: SourceLocation,
    },
    /// Script `import foo.bar;` / `import "pkg.*";` — registers component short-name aliases.
    Import {
        path: String,
        wildcard: bool,
        loc: SourceLocation,
    },
    Return_ {
        value: Option<Expression>,
        loc: SourceLocation,
    },
    Try {
        body: Vec<Statement>,
        catches: Vec<CatchClause>,
        finally: Option<Vec<Statement>>,
        loc: SourceLocation,
    },
    Throw {
        cf_type: String,
        message: Option<Expression>,
        detail: Option<Expression>,
        error_code: Option<Expression>,
        extended_info: Option<Expression>,
        loc: SourceLocation,
    },
    AppendQuerySql {
        fragment: Box<QueryBodyNode>,
        loc: SourceLocation,
    },
    Query {
        name: Option<String>,
        datasource: Option<Expression>,
        #[serde(default)]
        attribute_collection: Option<Expression>,
        result: Option<String>,
        /// `dbtype="query"` → Query of Queries; `hql` left unsupported at codegen.
        dbtype: Option<String>,
        max_rows: Option<Expression>,
        timeout: Option<Expression>,
        username: Option<Expression>,
        password: Option<Expression>,
        cached_within: Option<Expression>,
        cached_after: Option<Expression>,
        /// CF `returntype` = query|array|struct|… — non-query forms noted at emit.
        return_type: Option<String>,
        body: Vec<QueryBodyNode>,
        loc: SourceLocation,
    },
    StoredProc {
        procedure: Expression,
        datasource: Option<Expression>,
        result: Option<String>,
        return_code: bool,
        params: Vec<ProcParamNode>,
        results: Vec<ProcResultNode>,
        loc: SourceLocation,
    },
    DbInfo {
        name: Option<Expression>,
        info_type: Option<Expression>,
        attribute_collection: Option<Expression>,
        datasource: Option<Expression>,
        table: Option<Expression>,
        pattern: Option<Expression>,
        dbname: Option<Expression>,
        loc: SourceLocation,
    },
    Insert {
        datasource: Option<Expression>,
        table: String,
        form_fields: Option<String>,
        username: Option<Expression>,
        password: Option<Expression>,
        loc: SourceLocation,
    },
    Update {
        datasource: Option<Expression>,
        table: String,
        form_fields: Option<String>,
        username: Option<Expression>,
        password: Option<Expression>,
        loc: SourceLocation,
    },
    Include {
        template: Expression,
        #[serde(default)]
        run_once: Option<Expression>,
        loc: SourceLocation,
    },
    Invoke {
        component: Option<Expression>,
        /// Method name: literal (`"foo"`) or dynamic (`#arguments.method#` → Variable).
        method: Expression,
        arg_collection: Option<Expression>,
        named_args: Vec<(String, Expression)>,
        return_var: Option<String>,
        loc: SourceLocation,
    },
    Module {
        template: Expression,
        name: Option<String>,
        attribute_collection: Option<Expression>,
        /// Tag attributes other than template/name/attributeCollection.
        attributes: Vec<(String, Expression)>,
        /// Body between `<cfmodule>` and `</cfmodule>` (thisTag.generatedContent on end).
        body: Vec<TemplateNode>,
        /// True when a paired closing tag was present (end execution mode runs).
        has_end_tag: bool,
        loc: SourceLocation,
    },
    /// `<cfassociate basetag="…" datacollection="…">`
    Associate {
        base_tag: String,
        data_collection: Option<String>,
        loc: SourceLocation,
    },
    /// `<cfimport taglib="…" prefix="…">`
    ImportTaglib {
        taglib: String,
        prefix: String,
        loc: SourceLocation,
    },
    Abort {
        status_code: Option<Expression>,
        message: Option<Expression>,
        loc: SourceLocation,
    },
    Location {
        url: Expression,
        add_token: bool,
        #[serde(default)]
        status_code: Option<Expression>,
        loc: SourceLocation,
    },
    Lock {
        name: Option<Expression>,
        scope: Option<String>,
        timeout: Option<Expression>,
        lock_type: String,
        body: Vec<Statement>,
        loc: SourceLocation,
    },
    Transaction {
        action: TransactionAction,
        isolation: Option<String>,
        body: Vec<Statement>,
        loc: SourceLocation,
    },
    Application {
        attributes: Vec<(String, Expression)>,
        loc: SourceLocation,
    },
    Http {
        method: String,
        url: Expression,
        username: Option<Expression>,
        password: Option<Expression>,
        timeout: Option<Expression>,
        result: Option<String>,
        params: Vec<HttpParamNode>,
        #[serde(default)]
        options: Vec<(String, Expression)>,
        loc: SourceLocation,
    },
    File {
        action: FileAction,
        file: Option<Expression>,
        output: Option<Expression>,
        source: Option<Expression>,
        destination: Option<Expression>,
        variable: Option<String>,
        /// `result="…"` on upload — CF result struct name
        result: Option<String>,
        filefield: Option<Expression>,
        nameconflict: Option<Expression>,
        accept: Option<Expression>,
        strict: Option<Expression>,
        allowed_extensions: Option<Expression>,
        loc: SourceLocation,
    },
    Directory {
        action: DirectoryAction,
        directory: Expression,
        name: Option<String>,
        filter: Option<Expression>,
        new_directory: Option<Expression>,
        recurse: bool,
        loc: SourceLocation,
    },
    Mail {
        to: Expression,
        from: Expression,
        subject: Expression,
        mail_type: String,
        server: Option<Expression>,
        port: Option<Expression>,
        cc: Option<Expression>,
        bcc: Option<Expression>,
        replyto: Option<Expression>,
        charset: Option<Expression>,
        body: Vec<TemplateNode>,
        params: Vec<MailParamNode>,
        loc: SourceLocation,
    },
    MailPart {
        media_type: Expression,
        charset: Option<Expression>,
        wrap_text: Option<Expression>,
        body: Vec<TemplateNode>,
        loc: SourceLocation,
    },
    Header {
        name: Option<String>,
        #[serde(default)]
        name_expr: Option<Expression>,
        value: Option<Expression>,
        status_code: Option<Expression>,
        status_text: Option<Expression>,
        loc: SourceLocation,
    },
    Cookie {
        name: Expression,
        value: Expression,
        expires: Option<Expression>,
        domain: Option<Expression>,
        path: Option<Expression>,
        secure: bool,
        httponly: bool,
        loc: SourceLocation,
    },
    /// `<cfcontent type= … file= … reset= … deletefile= … filename=/variable=>`
    Content {
        content_type: Option<Expression>,
        reset: Option<Expression>,
        file: Option<Expression>,
        delete_file: Option<Expression>,
        /// Download name for Content-Disposition (migration-friendly; also Lucee-ish).
        filename: Option<Expression>,
        /// Serve string contents instead of a file (common with RTF templates).
        variable: Option<Expression>,
        loc: SourceLocation,
    },
    Log {
        text: Expression,
        log_type: String,
        file: Option<Expression>,
        application: Option<Expression>,
        loc: SourceLocation,
    },
    Dump {
        var: Expression,
        label: Option<Expression>,
        loc: SourceLocation,
    },
    Flush {
        interval: Option<Expression>,
        loc: SourceLocation,
    },
    Expr {
        expr: Expression,
        loc: SourceLocation,
    },
    Emit {
        expr: Expression,
        loc: SourceLocation,
    },
    /// `<cfsavecontent variable="…">…</cfsavecontent>`
    SaveContent {
        variable: Expression,
        body: Vec<TemplateNode>,
        #[serde(default)]
        append: Option<Expression>,
        #[serde(default)]
        trim: Option<Expression>,
        loc: SourceLocation,
    },
    /// `<cfsilent>…</cfsilent>`
    Silent {
        body: Vec<TemplateNode>,
        loc: SourceLocation,
    },
    /// `<cfrethrow>` / script `rethrow;`
    Rethrow {
        loc: SourceLocation,
    },
    /// `<cfexit>` / script `exit;`
    Exit {
        method: Option<String>,
        loc: SourceLocation,
    },
    /// `<cfsetting …>` — mostly advisory in PHP
    Setting {
        enable_cfoutput_only: Option<bool>,
        show_debug_output: Option<bool>,
        request_timeout: Option<Expression>,
        loc: SourceLocation,
    },
    /// `<cfsleep time="…">` — milliseconds
    Sleep {
        time: Expression,
        loc: SourceLocation,
    },
    /// `<cfxml variable="…">…</cfxml>` → DOMDocument
    Xml {
        variable: Expression,
        case_sensitive: bool,
        body: Vec<TemplateNode>,
        loc: SourceLocation,
    },
    /// `<cfhtmlhead text="…">` / body — collect for `<head>`
    HtmlHead {
        text: Option<Expression>,
        body: Vec<TemplateNode>,
        loc: SourceLocation,
    },
    /// `<cfhtmlbody …>` — collect for page body
    HtmlBody {
        text: Option<Expression>,
        position: Option<String>,
        body: Vec<TemplateNode>,
        loc: SourceLocation,
    },
    /// `<cfexecute name="…" …>`
    Execute {
        name: Expression,
        arguments: Option<Expression>,
        variable: Option<Expression>,
        output_file: Option<Expression>,
        timeout: Option<Expression>,
        body: Vec<TemplateNode>,
        loc: SourceLocation,
    },
    /// `<cftimer label="…">…</cftimer>`
    Timer {
        label: Option<Expression>,
        timer_type: Option<String>,
        body: Vec<TemplateNode>,
        loc: SourceLocation,
    },
    /// `<cftrace …>`
    Trace {
        text: Option<Expression>,
        var: Option<Expression>,
        category: Option<Expression>,
        trace_type: Option<String>,
        inline: bool,
        abort: bool,
        body: Vec<TemplateNode>,
        loc: SourceLocation,
    },
    /// `<cfprocessingdirective …>` — mostly advisory; may wrap a body (Masa layouts).
    ProcessingDirective {
        page_encoding: Option<String>,
        suppress_whitespace: Option<bool>,
        body: Vec<TemplateNode>,
        loc: SourceLocation,
    },
    /// `<cfwddx action="…" input="…" output="…">`
    Wddx {
        action: String,
        input: Expression,
        output: Option<Expression>,
        top_level_variable: Option<Expression>,
        loc: SourceLocation,
    },
    /// `<cfthread …>` — body runs synchronously in PHP
    Thread {
        name: Option<Expression>,
        action: Option<String>,
        duration: Option<Expression>,
        timeout: Option<Expression>,
        body: Vec<TemplateNode>,
        loc: SourceLocation,
    },
    Timeout {
        timespan: Option<Expression>,
        on_timeout: Option<Expression>,
        on_error: Option<Expression>,
        body: Vec<TemplateNode>,
        loc: SourceLocation,
    },
    /// `<cfzip action="…" file="…">` (+ optional `cfzipparam`)
    Zip {
        action: String,
        file: Expression,
        source: Option<Expression>,
        destination: Option<Expression>,
        entry_path: Option<Expression>,
        filter: Option<Expression>,
        variable: Option<Expression>,
        recurse: bool,
        params: Vec<ZipParamNode>,
        loc: SourceLocation,
    },
    /// `<cfftp action="…" server="…">`
    Ftp {
        action: String,
        server: Option<Expression>,
        username: Option<Expression>,
        password: Option<Expression>,
        port: Option<Expression>,
        timeout: Option<Expression>,
        passive: Option<bool>,
        secure: bool,
        local_file: Option<Expression>,
        remote_file: Option<Expression>,
        directory: Option<Expression>,
        existing: Option<Expression>,
        new_name: Option<Expression>,
        result: Option<String>,
        name: Option<String>,
        loc: SourceLocation,
    },
    /// `<cfldap action="query|add|…" server="…">`
    Ldap {
        action: String,
        server: Expression,
        port: Option<Expression>,
        username: Option<Expression>,
        password: Option<Expression>,
        start: Option<Expression>,
        filter: Option<Expression>,
        attributes: Option<Expression>,
        scope: Option<String>,
        dn: Option<Expression>,
        name: Option<String>,
        loc: SourceLocation,
    },
    /// `<cffileupload …>` — multi-file upload UI (HTML equivalent, not Adobe Ajax)
    FileUpload {
        name: Option<String>,
        url: Option<Expression>,
        max_files: Option<Expression>,
        max_file_size: Option<Expression>,
        extension_filter: Option<Expression>,
        label: Option<Expression>,
        loc: SourceLocation,
    },
    /// `<cfimage action="…" …>` → `\Cf\Image`
    Image {
        action: String,
        attrs: Vec<(String, Expression)>,
        loc: SourceLocation,
    },
    /// `<cffeed action="…" …>` → `\Cf\Feed`
    Feed {
        action: String,
        attrs: Vec<(String, Expression)>,
        loc: SourceLocation,
    },
    /// `<cfspreadsheet action="…" …>` → `\Cf\Spreadsheet`
    Spreadsheet {
        action: String,
        attrs: Vec<(String, Expression)>,
        loc: SourceLocation,
    },
    /// Generic `\Cf\{class}::run…` service tags (cache, pop, imap, error, auth, …)
    Service {
        class: String,
        action: String,
        attrs: Vec<(String, Expression)>,
        body: Vec<TemplateNode>,
        /// Result variable name (`name=` / `result=`) when the call returns data
        result: Option<String>,
        loc: SourceLocation,
    },
    /// Adobe UI / Ajax tags → `\Cf\*` HTML/JS widget classes
    UiWidget {
        kind: String,
        attrs: Vec<(String, Expression)>,
        body: Vec<TemplateNode>,
        loc: SourceLocation,
    },
    UnsupportedTag {
        name: String,
        raw: String,
        loc: SourceLocation,
    },
    ErrorNode {
        message: String,
        raw: String,
        loc: SourceLocation,
    },
}

impl Statement {
    pub fn loc(&self) -> &SourceLocation {
        match self {
            Statement::Set { loc, .. } => loc,
            Statement::SetChain { loc, .. } => loc,
            Statement::Param { loc, .. } => loc,
            Statement::Output { loc, .. } => loc,
            Statement::If { loc, .. } => loc,
            Statement::Switch { loc, .. } => loc,
            Statement::Loop { loc, .. } => loc,
            Statement::Break { loc, .. } => loc,
            Statement::Continue { loc, .. } => loc,
            Statement::Retry { loc } => loc,
            Statement::Return { loc, .. } => loc,
            Statement::Return_ { loc, .. } => loc,
            Statement::FunctionDecl { loc, .. } => loc,
            Statement::ComponentDecl { loc, .. } => loc,
            Statement::InterfaceDecl { loc, .. } => loc,
            Statement::StaticBlock { loc, .. } => loc,
            Statement::Property { loc, .. } => loc,
            Statement::Try { loc, .. } => loc,
            Statement::Throw { loc, .. } => loc,
            Statement::Query { loc, .. } | Statement::AppendQuerySql { loc, .. } => loc,
            Statement::StoredProc { loc, .. } => loc,
            Statement::DbInfo { loc, .. } => loc,
            Statement::Insert { loc, .. } => loc,
            Statement::Update { loc, .. } => loc,
            Statement::Include { loc, .. } => loc,
            Statement::Invoke { loc, .. } => loc,
            Statement::Module { loc, .. } => loc,
            Statement::Associate { loc, .. } => loc,
            Statement::ImportTaglib { loc, .. } => loc,
            Statement::Import { loc, .. } => loc,
            Statement::Abort { loc, .. } => loc,
            Statement::Location { loc, .. } => loc,
            Statement::Lock { loc, .. } => loc,
            Statement::Transaction { loc, .. } => loc,
            Statement::Application { loc, .. } => loc,
            Statement::Http { loc, .. } => loc,
            Statement::File { loc, .. } => loc,
            Statement::Directory { loc, .. } => loc,
            Statement::Mail { loc, .. } => loc,
            Statement::MailPart { loc, .. } => loc,
            Statement::Header { loc, .. } => loc,
            Statement::Cookie { loc, .. } => loc,
            Statement::Content { loc, .. } => loc,
            Statement::Log { loc, .. } => loc,
            Statement::Dump { loc, .. } => loc,
            Statement::Flush { loc, .. } => loc,
            Statement::Expr { loc, .. } | Statement::Emit { loc, .. } => loc,
            Statement::SaveContent { loc, .. } => loc,
            Statement::Silent { loc, .. } => loc,
            Statement::Rethrow { loc } => loc,
            Statement::Exit { loc, .. } => loc,
            Statement::Setting { loc, .. } => loc,
            Statement::Sleep { loc, .. } => loc,
            Statement::Xml { loc, .. } => loc,
            Statement::HtmlHead { loc, .. } => loc,
            Statement::HtmlBody { loc, .. } => loc,
            Statement::Execute { loc, .. } => loc,
            Statement::Timer { loc, .. } => loc,
            Statement::Trace { loc, .. } => loc,
            Statement::ProcessingDirective { loc, .. } => loc,
            Statement::Wddx { loc, .. } => loc,
            Statement::Thread { loc, .. } => loc,
            Statement::Timeout { loc, .. } => loc,
            Statement::Zip { loc, .. } => loc,
            Statement::Ftp { loc, .. } => loc,
            Statement::Ldap { loc, .. } => loc,
            Statement::FileUpload { loc, .. } => loc,
            Statement::Image { loc, .. } => loc,
            Statement::Feed { loc, .. } => loc,
            Statement::Spreadsheet { loc, .. } => loc,
            Statement::Service { loc, .. } => loc,
            Statement::UiWidget { loc, .. } => loc,
            Statement::UnsupportedTag { loc, .. } => loc,
            Statement::ErrorNode { loc, .. } => loc,
        }
    }
}

// ─── Template Nodes ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum TemplateNode {
    HtmlLiteral {
        text: String,
        loc: SourceLocation,
    },
    CfTag {
        stmt: Box<Statement>,
        loc: SourceLocation,
    },
    ScriptBlock {
        stmts: Vec<Statement>,
        loc: SourceLocation,
    },
}

// ─── Top-Level Document ───────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Document {
    Template {
        nodes: Vec<TemplateNode>,
        loc: SourceLocation,
    },
    Component {
        decl: Box<Statement>,
        loc: SourceLocation,
    },
}
