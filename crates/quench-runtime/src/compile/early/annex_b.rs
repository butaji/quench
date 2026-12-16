use super::*;

/// The function declarations, by span start, whose names a lexical binding visible to them
/// already takes, so Annex B does not hoist them: sorted, and usually none.
#[derive(Clone, Debug, Default)]
pub(in crate::compile) struct AnnexBCollisions(Vec<u32>);

impl AnnexBCollisions {
    pub(in crate::compile) fn contains(&self, start: u32) -> bool {
        self.0.binary_search(&start).is_ok()
    }
}

impl FromIterator<u32> for AnnexBCollisions {
    fn from_iter<I: IntoIterator<Item = u32>>(starts: I) -> Self {
        let mut starts: Vec<u32> = starts.into_iter().collect();
        starts.sort_unstable();
        starts.dedup();
        Self(starts)
    }
}

/// The collisions among `statements`' functions, and `known` ones (an eval caller's).
pub(in crate::compile) fn annex_b_lexical_collisions(
    statements: &[Statement<'_>],
    known: &AnnexBCollisions,
) -> AnnexBCollisions {
    let mut visible = Vec::new();
    push_lexical_names(statements, &mut visible);
    let mut collisions = known.0.clone();
    collect_annex_b_collisions(statements, &mut visible, &mut collisions);
    collisions.into_iter().collect()
}

pub(in crate::compile) fn annex_b_function_names(
    statements: &[Statement<'_>],
) -> Vec<(u32, String)> {
    #[derive(Default)]
    struct Names(Vec<(u32, String)>);
    impl<'a> AstVisitor<'a> for Names {
        fn interests(&self) -> AstInterests {
            // Nested functions own their declarations, not this variable scope.
            AstInterests::visit(&[AstKind::Function]).with_skip(AstMask::ARROWS_AND_CLASSES)
        }

        fn visit_function(&mut self, function: &Function<'a>, _: ScopeFlags) -> WalkControl {
            if function.r#type == oxc_ast::ast::FunctionType::FunctionDeclaration
                && let Some(name) = annex_b_function_name(function)
            {
                self.0.push((function.span.start, name.to_string()));
            }
            WalkControl::Skip
        }
    }
    let mut names = Names::default();
    for statement in statements {
        ast_visit::visit_statement(&mut names, statement);
    }
    names.0
}

pub(in crate::compile) fn annex_b_function_eligible(function: &oxc_ast::ast::Function<'_>) -> bool {
    !function.r#async && !function.generator && function.id.is_some()
}

pub(in crate::compile) fn annex_b_function_name<'a>(
    function: &oxc_ast::ast::Function<'a>,
) -> Option<&'a str> {
    annex_b_function_eligible(function).then(|| {
        function
            .id
            .as_ref()
            .expect("eligible Annex B function has a name")
            .name
            .as_str()
    })
}

/// Pushes the names `statements` declare with `let`, `const` or `class` onto `names`.
pub(in crate::compile) fn push_lexical_names<'a>(
    statements: &[Statement<'a>],
    names: &mut Vec<&'a str>,
) {
    for statement in statements {
        match statement {
            Statement::VariableDeclaration(declaration)
                if declaration.kind != VariableDeclarationKind::Var =>
            {
                declaration
                    .declarations
                    .iter()
                    .for_each(|item| pattern_names(&item.id, &mut |name| names.push(name)));
            }
            Statement::ClassDeclaration(class) => {
                names.extend(class.id.as_ref().map(|identifier| identifier.name.as_str()))
            }
            _ => {}
        }
    }
}

/// Pushes the names of the Annex B functions `statements` declare directly onto `names`.
pub(in crate::compile) fn push_block_function_names<'a>(
    statements: &[Statement<'a>],
    names: &mut Vec<&'a str>,
) {
    names.extend(statements.iter().filter_map(|statement| {
        match statement_without_labels(statement) {
            Statement::FunctionDeclaration(function) => annex_b_function_name(function),
            _ => None,
        }
    }));
}

/// Runs `walk` with `push`'s names visible on top of `visible`, which it leaves as found.
pub(in crate::compile) fn with_names<'a>(
    visible: &mut Vec<&'a str>,
    push: impl FnOnce(&mut Vec<&'a str>),
    walk: impl FnOnce(&mut Vec<&'a str>),
) {
    let depth = visible.len();
    push(visible);
    walk(visible);
    visible.truncate(depth);
}

/// Records a function declaration whose name a lexical binding visible to it (`visible`)
/// already takes.
pub(in crate::compile) fn record_collision(
    function: &Function<'_>,
    visible: &[&str],
    collisions: &mut Vec<u32>,
) {
    if let Some(identifier) = &function.id
        && visible.contains(&identifier.name.as_str())
    {
        collisions.push(function.span.start);
    }
}

pub(in crate::compile) fn collect_annex_b_collisions<'a>(
    statements: &[Statement<'a>],
    visible: &mut Vec<&'a str>,
    collisions: &mut Vec<u32>,
) {
    for statement in statements {
        match statement {
            Statement::BlockStatement(block) => {
                collect_block_collisions(&block.body, visible, collisions)
            }
            Statement::FunctionDeclaration(function) => {
                record_collision(function, visible, collisions)
            }
            Statement::IfStatement(statement) => {
                collect_annex_b_one(&statement.consequent, visible, collisions);
                if let Some(alternate) = &statement.alternate {
                    collect_annex_b_one(alternate, visible, collisions);
                }
            }
            Statement::ForInStatement(statement) => {
                collect_loop_collisions(&statement.left, &statement.body, visible, collisions);
            }
            Statement::ForOfStatement(statement) => {
                collect_loop_collisions(&statement.left, &statement.body, visible, collisions);
            }
            _ => collect_nested_collisions(statement, visible, collisions),
        }
    }
}

/// The collisions of a statement whose bodies nest in a loop head, a label, a scope or a `try`.
pub(in crate::compile) fn collect_nested_collisions<'a>(
    statement: &Statement<'a>,
    visible: &mut Vec<&'a str>,
    collisions: &mut Vec<u32>,
) {
    match statement {
        Statement::ForStatement(statement) => {
            collect_for_collisions(statement, visible, collisions)
        }
        Statement::LabeledStatement(statement) => {
            collect_annex_b_one(&statement.body, visible, collisions)
        }
        Statement::WithStatement(statement) => {
            collect_annex_b_one(&statement.body, visible, collisions)
        }
        Statement::WhileStatement(statement) => {
            collect_annex_b_one(&statement.body, visible, collisions)
        }
        Statement::DoWhileStatement(statement) => {
            collect_annex_b_one(&statement.body, visible, collisions)
        }
        Statement::SwitchStatement(statement) => {
            let cases = || statement.cases.iter().map(|case| &case.consequent[..]);
            collect_scope_collisions(cases, visible, collisions);
        }
        Statement::TryStatement(statement) => {
            collect_try_collisions(statement, visible, collisions)
        }
        _ => {}
    }
}

/// The collisions of a `for` statement's head bindings with the names its body's functions take.
pub(in crate::compile) fn collect_for_collisions<'a>(
    statement: &oxc_ast::ast::ForStatement<'a>,
    visible: &mut Vec<&'a str>,
    collisions: &mut Vec<u32>,
) {
    with_names(
        visible,
        |names| {
            if let Some(oxc_ast::ast::ForStatementInit::VariableDeclaration(declaration)) =
                &statement.init
                && declaration.kind != VariableDeclarationKind::Var
            {
                declaration
                    .declarations
                    .iter()
                    .for_each(|item| pattern_names(&item.id, &mut |name| names.push(name)));
            }
        },
        |visible| collect_annex_b_one(&statement.body, visible, collisions),
    )
}

/// The collisions of a `try` statement: its block, its catch parameter's names and body, and its
/// `finally` block.
pub(in crate::compile) fn collect_try_collisions<'a>(
    statement: &oxc_ast::ast::TryStatement<'a>,
    visible: &mut Vec<&'a str>,
    collisions: &mut Vec<u32>,
) {
    collect_block_collisions(&statement.block.body, visible, collisions);
    if let Some(handler) = &statement.handler {
        with_names(
            visible,
            |names| {
                if let Some(parameter) = &handler.param
                    && !matches!(parameter.pattern, BindingPattern::BindingIdentifier(_))
                {
                    pattern_names(&parameter.pattern, &mut |name| names.push(name));
                }
            },
            |visible| collect_block_collisions(&handler.body.body, visible, collisions),
        );
    }
    if let Some(finalizer) = &statement.finalizer {
        collect_block_collisions(&finalizer.body, visible, collisions);
    }
}

pub(in crate::compile) fn collect_block_collisions<'a>(
    statements: &[Statement<'a>],
    visible: &mut Vec<&'a str>,
    collisions: &mut Vec<u32>,
) {
    collect_scope_collisions(|| std::iter::once(statements), visible, collisions);
}

/// The collisions in one block scope, a block's statements or a switch's cases (`lists`):
/// a function declared directly in it collides with the scope's lexical names and those
/// visible outside; nested statements also see the scope's own Annex B functions.
pub(in crate::compile) fn collect_scope_collisions<
    'a,
    's,
    L: Iterator<Item = &'s [Statement<'a>]>,
>(
    lists: impl Fn() -> L,
    visible: &mut Vec<&'a str>,
    collisions: &mut Vec<u32>,
) where
    'a: 's,
{
    with_names(
        visible,
        |names| lists().for_each(|statements| push_lexical_names(statements, names)),
        |visible| {
            let lexical = visible.len();
            lists().for_each(|statements| push_block_function_names(statements, visible));
            for statement in lists().flatten().map(statement_without_labels) {
                match statement {
                    Statement::FunctionDeclaration(function) => {
                        record_collision(function, &visible[..lexical], collisions)
                    }
                    _ => collect_annex_b_one(statement, visible, collisions),
                }
            }
        },
    );
}

pub(in crate::compile) fn collect_annex_b_one<'a>(
    statement: &Statement<'a>,
    visible: &mut Vec<&'a str>,
    collisions: &mut Vec<u32>,
) {
    collect_annex_b_collisions(std::slice::from_ref(statement), visible, collisions);
}

pub(in crate::compile) fn collect_loop_collisions<'a>(
    left: &oxc_ast::ast::ForStatementLeft<'a>,
    body: &Statement<'a>,
    visible: &mut Vec<&'a str>,
    collisions: &mut Vec<u32>,
) {
    with_names(
        visible,
        |names| {
            if let oxc_ast::ast::ForStatementLeft::VariableDeclaration(declaration) = left
                && declaration.kind != VariableDeclarationKind::Var
            {
                declaration
                    .declarations
                    .iter()
                    .for_each(|item| pattern_names(&item.id, &mut |name| names.push(name)));
            }
        },
        |visible| collect_annex_b_one(body, visible, collisions),
    );
}
