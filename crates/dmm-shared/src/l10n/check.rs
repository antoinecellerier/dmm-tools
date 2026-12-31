//! The test that stands in for compile-time message checks: every
//! [`tr!`](crate::tr) in a crate's source names an en-US message, passes
//! exactly the variables that message uses, and every message and attribute
//! a crate owns is used and has its variables explained to translators, and
//! every translation of its files on disk is compiled in.
//!
//! Each crate runs [`check`] over its own `src/` from a test. The scan reads
//! source text, so code behind `cfg` for another platform counts too. It
//! skips comments, string literals and `#[cfg(test)]` modules, inline or in a
//! file of their own, whose lookups are checked when the tests run.

use super::Resource;
use fluent_syntax::ast;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// One `tr!` call in the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    pub file: PathBuf,
    pub line: usize,
    /// `message` or `message.attribute`.
    pub id: String,
    /// The variable names passed, in call order.
    pub args: Vec<String>,
    /// A `said!` call, which takes the message's `.hover` and `.a11y` too,
    /// where it has them, and passes the variables of all three.
    pub whole: bool,
}

/// Every `tr!` call in the `.rs` files under `dir`, but those of its test
/// modules.
pub fn scan(dir: &Path) -> Vec<Use> {
    let mut files = Vec::new();
    collect_rs(dir, &mut files);
    files.sort();
    let texts: Vec<_> = files
        .iter()
        .map(|f| (f, std::fs::read_to_string(f).unwrap_or_default()))
        .collect();
    let tests: Vec<PathBuf> = texts
        .iter()
        .flat_map(|(f, text)| {
            let names = test_modules(blank(text).1.as_bytes());
            names.into_iter().map(|module| module_path(f, &module.name))
        })
        .collect();
    texts
        .iter()
        // Each path has no extension: it covers the module's file and the
        // folder of those under it.
        .filter(|(f, _)| !tests.iter().any(|t| f.with_extension("").starts_with(t)))
        .flat_map(|(f, text)| {
            scan_text(text)
                .into_iter()
                .map(|(line, id, args, whole)| Use {
                    file: f.to_path_buf(),
                    line,
                    id,
                    args,
                    whole,
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The path without extension of the module `name` declared in `file`.
fn module_path(file: &Path, name: &str) -> PathBuf {
    let own = file.with_extension("");
    match own.file_name().and_then(|stem| stem.to_str()) {
        Some("mod" | "lib" | "main") => own.with_file_name(name),
        _ => own.join(name),
    }
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// `(line, id, variable names)` of each `tr!` call in `text`, and of both
/// messages of each `tr_keys!` call (its own, and `KEY_HINT`), outside
/// comments, string literals and inline `#[cfg(test)]` modules.
fn scan_text(text: &str) -> Vec<(usize, String, Vec<String>, bool)> {
    let (text, bare) = blank(text);
    let mut out = Vec::new();
    for opening in ["tr!(", "tr_keys!(", "said!("] {
        let (keyed, whole) = (opening == "tr_keys!(", opening == "said!(");
        let mut from = 0;
        while let Some(at) = bare[from..].find(opening) {
            let start = from + at;
            from = start + opening.len();
            // A word ending in `tr` (`attr!(`) is another macro.
            let before = bare[..start].chars().next_back();
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let Some(args) = split_args(&text[from..]) else {
                continue;
            };
            let line = text[..start].matches('\n').count() + 1;
            let Some(id) = args.get(1).and_then(|a| string_literal(a)) else {
                continue;
            };
            let names: Vec<String> = args[2..]
                .iter()
                .filter_map(|a| a.split_once('=').map(|(n, _)| n.trim().to_string()))
                .collect();
            if keyed {
                // The keys go to the hint, with the message's text.
                let own = names.iter().filter(|n| *n != "keys").cloned().collect();
                let hint = vec!["keys".to_string(), "text".to_string()];
                out.push((line, super::KEY_HINT.to_string(), hint, false));
                out.push((line, id, own, false));
            } else {
                out.push((line, id, names, whole));
            }
        }
    }
    out.sort();
    out
}

/// `text` with its comments and inline `#[cfg(test)]` modules blanked, and
/// that again with the insides of string and character literals blanked
/// too. Each blanked byte becomes a space and newlines stay, so offsets and
/// line numbers match the source in both.
fn blank(text: &str) -> (String, String) {
    fn spaces(v: &mut [u8]) {
        for b in v.iter_mut().filter(|b| **b != b'\n') {
            *b = b' ';
        }
    }
    let b = text.as_bytes();
    let mut code = b.to_vec();
    let mut bare = b.to_vec();
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    let mut i = 0;
    while i < b.len() {
        let ident_before = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
        if b[i..].starts_with(b"//") {
            let end = b[i..]
                .iter()
                .position(|&c| c == b'\n')
                .map_or(b.len(), |n| i + n);
            spaces(&mut code[i..end]);
            spaces(&mut bare[i..end]);
            i = end;
        } else if b[i..].starts_with(b"/*") {
            // Block comments nest.
            let (mut j, mut depth) = (i + 2, 1);
            while j < b.len() && depth > 0 {
                if b[j..].starts_with(b"/*") {
                    depth += 1;
                    j += 2;
                } else if b[j..].starts_with(b"*/") {
                    depth -= 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            spaces(&mut code[i..j]);
            spaces(&mut bare[i..j]);
            i = j;
        } else if b[i] == b'"' {
            let mut j = i + 1;
            while j < b.len() && b[j] != b'"' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            let j = j.min(b.len());
            spaces(&mut bare[i + 1..j]);
            i = j + 1;
        } else if !ident_before && (b[i] == b'r' || (b[i] == b'b' && at(i + 1) == b'r')) {
            // `r"…"`, `r#"…"#`, `br"…"`: no escapes, closed by the quote
            // and as many `#`.
            let r = if b[i] == b'r' { i } else { i + 1 };
            let hashes = b[r + 1..].iter().take_while(|&&c| c == b'#').count();
            let open = r + 1 + hashes;
            if at(open) != b'"' {
                i += 1;
                continue;
            }
            let mut close = vec![b'"'];
            close.extend(std::iter::repeat_n(b'#', hashes));
            let end = b[open + 1..]
                .windows(close.len())
                .position(|w| w == close.as_slice())
                .map_or(b.len(), |n| open + 1 + n);
            spaces(&mut bare[open + 1..end]);
            i = end + close.len();
        } else if b[i] == b'\'' {
            // A character literal, or else a lifetime or label.
            let end = if at(i + 1) == b'\\' {
                let s = (i + 3).min(b.len());
                b[s..].iter().position(|&c| c == b'\'').map(|n| s + n)
            } else {
                text[i + 1..]
                    .chars()
                    .next()
                    .map(|c| i + 1 + c.len_utf8())
                    .filter(|&e| at(e) == b'\'')
            };
            match end {
                Some(end) => {
                    spaces(&mut bare[i + 1..end]);
                    i = end + 1;
                }
                None => i += 1,
            }
        } else {
            i += 1;
        }
    }
    for module in test_modules(&bare) {
        if let Some(range) = module.inline {
            spaces(&mut code[range.clone()]);
            spaces(&mut bare[range]);
        }
    }
    (
        String::from_utf8_lossy(&code).into_owned(),
        String::from_utf8_lossy(&bare).into_owned(),
    )
}

/// A `#[cfg(test)]` module, and where all of it is if it is not in a file of
/// its own.
struct TestModule {
    name: String,
    inline: Option<std::ops::Range<usize>>,
}

/// The test modules in `bare`, where comments and literals can't fake one.
fn test_modules(bare: &[u8]) -> Vec<TestModule> {
    const CFG: &[u8] = b"#[cfg(test)]";
    let word = |from: usize| {
        let c = |c: &&u8| c.is_ascii_alphanumeric() || **c == b'_';
        from + bare[from..].iter().take_while(c).count()
    };
    let space = |from: usize| {
        let c = |c: &&u8| c.is_ascii_whitespace();
        from + bare[from..].iter().take_while(c).count()
    };
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(n) = find(&bare[from..], CFG) {
        let start = from + n;
        from = start + CFG.len();
        let mut at = space(from);
        if &bare[at..word(at)] == b"pub" {
            at = space(word(at));
            if bare.get(at) == Some(&b'(') {
                let Some(close) = find(&bare[at..], b")") else {
                    break;
                };
                at = space(at + close + 1);
            }
        }
        if &bare[at..word(at)] != b"mod" {
            continue;
        }
        let name = space(word(at));
        let end = word(name);
        let open = space(end);
        let inline = match bare.get(open) {
            Some(b';') => None,
            Some(b'{') => {
                from = block_end(bare, open);
                Some(start..from)
            }
            _ => continue,
        };
        out.push(TestModule {
            name: String::from_utf8_lossy(&bare[name..end]).into_owned(),
            inline,
        });
    }
    out
}

/// Past the brace that closes the one at `open`.
fn block_end(bare: &[u8], open: usize) -> usize {
    let mut depth = 0usize;
    for (at, c) in bare.iter().enumerate().skip(open) {
        match c {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return at + 1;
        }
    }
    bare.len()
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// The top-level comma-separated arguments of a call whose `(` was just
/// passed, up to its `)`.
fn split_args(text: &str) -> Option<Vec<String>> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                current.push(c);
                while let Some(c) = chars.next() {
                    current.push(c);
                    match c {
                        '\\' => current.extend(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '(' | '[' | '{' => {
                depth += 1;
                current.push(c);
            }
            ')' | ']' | '}' if depth == 0 => {
                args.push(current.trim().to_string());
                args.retain(|a| !a.is_empty());
                return Some(args);
            }
            ')' | ']' | '}' => {
                depth -= 1;
                current.push(c);
            }
            ',' if depth == 0 => args.push(std::mem::take(&mut current).trim().to_string()),
            _ => current.push(c),
        }
    }
    None
}

fn string_literal(arg: &str) -> Option<String> {
    arg.strip_prefix('"')?.strip_suffix('"').map(str::to_string)
}

/// What a message (or attribute) needs: the variables its pattern and the
/// messages it references use.
#[derive(Debug, Default)]
struct Messages {
    /// `id` or `id.attribute` → variables used directly.
    variables: BTreeMap<String, BTreeSet<String>>,
    /// `id` or `id.attribute` → message ids it references.
    references: BTreeMap<String, BTreeSet<String>>,
    /// Which resource path defines each message id.
    defined_in: BTreeMap<String, &'static str>,
    /// The translator comments each message id sits under: its own, its
    /// group's and its file's.
    comments: BTreeMap<String, String>,
}

impl Messages {
    fn needed(&self, id: &str) -> BTreeSet<String> {
        let mut seen = BTreeSet::new();
        let mut out = BTreeSet::new();
        let mut stack = vec![id.to_string()];
        while let Some(id) = stack.pop() {
            if !seen.insert(id.clone()) {
                continue;
            }
            out.extend(self.variables.get(&id).into_iter().flatten().cloned());
            stack.extend(self.references.get(&id).into_iter().flatten().cloned());
        }
        out
    }
}

/// Problems with the en-US `resources` against the uses under `src`: an id
/// en-US lacks, variables that differ from what the message uses, a syntax
/// error or a duplicate id; and in the `owned` resource paths, a message or
/// attribute that nothing uses or references, or a variable (selectors
/// included) that its message's comment, group comment or file comment
/// doesn't name as `$variable`; and a translation on disk that `resources`
/// leaves out ([`unlisted`]). Empty when all is well.
pub fn check(src: &Path, resources: &[Resource], owned: &[&str]) -> Vec<String> {
    let mut problems = check_uses(&scan(src), resources, owned);
    problems.extend(unlisted(resources));
    problems
}

/// Translations the binary would never show: for each en-US file in
/// `resources`, a copy under another `i18n/<locale>/` with no `ftl!` line of
/// its own. A file a language lacks is no problem, as it shows in English;
/// one it has must be compiled in.
fn unlisted(resources: &[Resource]) -> Vec<String> {
    let i18n = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../i18n");
    let listed: BTreeSet<(&str, &str)> = resources.iter().map(|r| (r.locale, r.path)).collect();
    let mut locales: Vec<String> = std::fs::read_dir(&i18n)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    locales.sort();
    let mut problems = Vec::new();
    for r in resources.iter().filter(|r| r.locale == super::EN_US.id) {
        for locale in &locales {
            if !listed.contains(&(locale.as_str(), r.path))
                && i18n.join(locale).join(r.path).is_file()
            {
                problems.push(format!(
                    "i18n/{locale}/{}: not compiled in; add its `ftl!` line beside the en-US one",
                    r.path
                ));
            }
        }
    }
    problems
}

fn check_uses(uses: &[Use], resources: &[Resource], owned: &[&str]) -> Vec<String> {
    let mut problems = Vec::new();
    let messages = parse(resources, &mut problems);
    let mut used = BTreeSet::new();
    for u in uses {
        let at = format!("{}:{}", u.file.display(), u.line);
        let attributes: &[&str] = if u.whole {
            &["", ".hover", ".a11y"]
        } else {
            &[""]
        };
        let ids = attributes.iter().map(|a| format!("{}{a}", u.id));
        let ids: Vec<String> = ids
            .filter(|id| messages.variables.contains_key(id))
            .collect();
        if ids.is_empty() {
            problems.push(format!("{at}: no en-US message `{}`", u.id));
            continue;
        }
        let given: BTreeSet<String> = u.args.iter().cloned().collect();
        let needed: BTreeSet<String> = ids.iter().flat_map(|id| messages.needed(id)).collect();
        used.extend(ids);
        if given != needed {
            problems.push(format!(
                "{at}: `{}` takes {needed:?}, the call passes {given:?}",
                u.id
            ));
        }
    }
    let referenced: BTreeSet<&String> = messages.references.values().flatten().collect();
    for (key, variables) in &messages.variables {
        let id = key.split_once('.').map_or(key.as_str(), |(m, _)| m);
        let path = messages.defined_in[id];
        if !owned.contains(&path) {
            continue;
        }
        if !used.contains(key) && !referenced.contains(key) {
            problems.push(format!("{path}: `{key}` is never used"));
        }
        let comment = &messages.comments[id];
        let unexplained: BTreeSet<&String> = variables
            .iter()
            .filter(|v| !names_variable(comment, v))
            .collect();
        if !unexplained.is_empty() {
            problems.push(format!(
                "{path}: `{key}` uses {unexplained:?}, which no comment above it explains"
            ));
        }
    }
    problems
}

/// Whether `comment` names `$variable` as a whole word.
fn names_variable(comment: &str, variable: &str) -> bool {
    let needle = format!("${variable}");
    comment.match_indices(&needle).any(|(at, _)| {
        !comment[at + needle.len()..]
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-')
    })
}

fn parse(resources: &[Resource], problems: &mut Vec<String>) -> Messages {
    let mut messages = Messages::default();
    for r in resources.iter().filter(|r| r.locale == super::EN_US.id) {
        let resource = match fluent_syntax::parser::parse(r.source) {
            Ok(res) => res,
            Err((res, errors)) => {
                problems.push(format!("en-US/{}: {errors:?}", r.path));
                res
            }
        };
        // A `###` comment speaks for its file, a `##` one for the messages
        // up to the next.
        let (mut file, mut group) = (String::new(), String::new());
        for entry in resource.body {
            let m = match entry {
                ast::Entry::Message(m) => m,
                ast::Entry::ResourceComment(c) => {
                    file = file + "\n" + &c.content.join("\n");
                    continue;
                }
                ast::Entry::GroupComment(c) => {
                    group = c.content.join("\n");
                    continue;
                }
                _ => continue,
            };
            let id = m.id.name.to_string();
            if messages.defined_in.insert(id.clone(), r.path).is_some() {
                problems.push(format!("en-US/{}: `{id}` is defined twice", r.path));
            }
            let own = m.comment.as_ref().map(|c| c.content.join("\n"));
            let comment = [own.unwrap_or_default().as_str(), &group, &file].join("\n");
            messages.comments.insert(id.clone(), comment);
            if let Some(value) = &m.value {
                record(&mut messages, &id, value);
            }
            for a in &m.attributes {
                record(&mut messages, &format!("{id}.{}", a.id.name), &a.value);
            }
        }
    }
    messages
}

fn record(messages: &mut Messages, key: &str, pattern: &ast::Pattern<&str>) {
    let mut variables = BTreeSet::new();
    let mut references = BTreeSet::new();
    walk_pattern(pattern, &mut variables, &mut references);
    messages.variables.insert(key.to_string(), variables);
    messages.references.insert(key.to_string(), references);
}

fn walk_pattern(p: &ast::Pattern<&str>, vars: &mut BTreeSet<String>, refs: &mut BTreeSet<String>) {
    for element in &p.elements {
        if let ast::PatternElement::Placeable { expression } = element {
            walk_expression(expression, vars, refs);
        }
    }
}

fn walk_expression(
    e: &ast::Expression<&str>,
    vars: &mut BTreeSet<String>,
    refs: &mut BTreeSet<String>,
) {
    match e {
        ast::Expression::Select { selector, variants } => {
            walk_inline(selector, vars, refs);
            for v in variants {
                walk_pattern(&v.value, vars, refs);
            }
        }
        ast::Expression::Inline(i) => walk_inline(i, vars, refs),
    }
}

fn walk_inline(
    i: &ast::InlineExpression<&str>,
    vars: &mut BTreeSet<String>,
    refs: &mut BTreeSet<String>,
) {
    match i {
        ast::InlineExpression::VariableReference { id } => {
            vars.insert(id.name.to_string());
        }
        ast::InlineExpression::MessageReference { id, attribute } => {
            refs.insert(match attribute {
                Some(a) => format!("{}.{}", id.name, a.name),
                None => id.name.to_string(),
            });
        }
        ast::InlineExpression::FunctionReference { arguments, .. } => {
            for p in &arguments.positional {
                walk_inline(p, vars, refs);
            }
            for n in &arguments.named {
                walk_inline(&n.value, vars, refs);
            }
        }
        ast::InlineExpression::Placeable { expression } => walk_expression(expression, vars, refs),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_translation_left_out_of_the_build_is_named() {
        let en = Resource {
            locale: "en-US",
            path: "shared.ftl",
            source: "",
        };
        let fr = Resource { locale: "fr", ..en };
        let problems = unlisted(&[en, fr]);
        assert!(
            problems
                .iter()
                .any(|p| p.starts_with("i18n/zh-CN/shared.ftl: not compiled in")),
            "{problems:#?}"
        );
        assert!(
            !problems.iter().any(|p| p.contains("/fr/")),
            "{problems:#?}"
        );
    }

    #[test]
    fn calls_are_found_across_lines_and_past_nested_commas() {
        let src = r#"
fn f() {
    let a = tr!(l, "plain");
    let b = tr!(
        self.l10n(),
        "with-args",
        model = format!("{}, {}", x, y),
        n = v.len(),
    );
    // tr!(l, "in-a-comment")
    let c = x; // tr!(l, "after-code")
    /* tr!(l, "in-a-block") /* nested */ tr!(l, "still-in-it") */
    let s = "tr!(l, \"in-a-string\")";
    attr!(l, "another-macro");
}
#[cfg(test)]
mod tests {
    fn t() { tr!(l, "in-a-test"); }
}
"#;
        let found: Vec<(String, Vec<String>)> = scan_text(src)
            .into_iter()
            .map(|(_, id, args, _)| (id, args))
            .collect();
        assert_eq!(
            found,
            [
                ("plain".to_string(), vec![]),
                (
                    "with-args".to_string(),
                    vec!["model".to_string(), "n".to_string()]
                ),
            ]
        );
    }

    /// A `tr_keys!` call uses two messages: the one it names, without the
    /// keys, and the hint that adds them.
    #[test]
    fn a_keyed_call_uses_the_key_hint_too() {
        let src = r#"
fn f() {
    let a = tr_keys!(l, "chip.hover", keys = &keys, window = w);
    let b = tr_keys!(l, "hint", keys = keys);
}
"#;
        let found: Vec<(String, Vec<String>)> = scan_text(src)
            .into_iter()
            .map(|(_, id, args, _)| (id, args))
            .collect();
        let names = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(
            found,
            [
                ("chip.hover".to_string(), names(&["window"])),
                ("shortcuts-key-hint".to_string(), names(&["keys", "text"])),
                ("hint".to_string(), names(&[])),
                ("shortcuts-key-hint".to_string(), names(&["keys", "text"])),
            ]
        );
    }

    /// An inline test module ends at its closing brace, braces in its
    /// literals and comments aside, and one in a file of its own hides nothing
    /// of the file that declares it.
    #[test]
    fn only_inline_test_modules_are_skipped() {
        let src = r##"
#[cfg(test)]
mod tests;
fn f() { tr!(l, "after-out-of-line"); }
#[cfg(test)]
mod tests {
    fn t() {
        let _ = ('{', "}}", r#"{"#, b'{');
        // }
        tr!(l, "in-a-test");
    }
}
fn g<'a>(s: &'a str) { tr!(l, "after-inline"); }
"##;
        let found: Vec<String> = scan_text(src).into_iter().map(|(_, id, ..)| id).collect();
        assert_eq!(found, ["after-out-of-line", "after-inline"]);
    }

    /// A test module's file and those under it are skipped, wherever the
    /// module is declared, and no other file.
    #[test]
    fn the_files_of_test_modules_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let module = "#[cfg(test)]\npub(crate) mod tests;\n";
        for (file, text) in [
            ("lib.rs", format!("{module}mod a; mod b; mod testsuite;")),
            ("tests.rs", String::new()),
            ("tests/more.rs", String::new()),
            ("testsuite.rs", String::new()),
            ("a.rs", module.to_string()),
            ("a/tests.rs", String::new()),
            ("b/mod.rs", module.to_string()),
            ("b/tests/mod.rs", String::new()),
            ("b/c.rs", String::new()),
        ] {
            let path = dir.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let used = format!("{text}\nfn f() {{ tr!(l, \"{file}\"); }}");
            std::fs::write(path, used).unwrap();
        }
        let mut found: Vec<_> = scan(dir.path()).into_iter().map(|u| u.id).collect();
        found.sort();
        assert_eq!(
            found,
            ["a.rs", "b/c.rs", "b/mod.rs", "lib.rs", "testsuite.rs"]
        );
    }

    /// Each attribute counts as used on its own, and each variable must be
    /// named in a comment that covers its message.
    #[test]
    fn attributes_are_used_and_variables_explained_one_by_one() {
        let source = "### $file is explained for the whole file.\n\
                      # $own is explained here.\n\
                      a = { $own } { $file }\n    .hover = { $other }\n    .unused = Unused\n\
                      ## $grouped is explained for this group.\n\n\
                      b = { $grouped ->\n   *[x] { $owner }\n}\n\
                      ##\n\n\
                      c = { $grouped }\n";
        let resources = [Resource {
            locale: "en-US",
            path: "t.ftl",
            source,
        }];
        let used = |id: &str, args: &[&str]| Use {
            file: PathBuf::from("f.rs"),
            line: 1,
            id: id.to_string(),
            args: args.iter().map(|a| a.to_string()).collect(),
            whole: false,
        };
        let uses = [
            used("a", &["own", "file"]),
            used("a.hover", &["other"]),
            used("b", &["grouped", "owner"]),
            used("c", &["grouped"]),
        ];
        let problems = check_uses(&uses, &resources, &["t.ftl"]);
        assert_eq!(
            problems,
            [
                "t.ftl: `a.hover` uses {\"other\"}, which no comment above it explains",
                "t.ftl: `a.unused` is never used",
                "t.ftl: `b` uses {\"owner\"}, which no comment above it explains",
                "t.ftl: `c` uses {\"grouped\"}, which no comment above it explains",
            ]
        );
    }

    /// `said!` uses the attributes its message has, passes the variables of
    /// them all, and needs none of the parts to be there.
    #[test]
    fn a_control_uses_its_whole_message() {
        let source = "# $tag is the release.\n\
                      a = A\n    .hover = Open { $tag }\n    .a11y = Release { $tag }\n\
                      b =\n    .hover = Only a hover\n    .other = Never said\n";
        let resources = [Resource {
            locale: "en-US",
            path: "t.ftl",
            source,
        }];
        let uses: Vec<Use> = scan_text(
            r#"said!(cx, "a", tag = tag); said!(cx, "b").keys(k); said!(cx, "a"); said!(cx, "c");"#,
        )
        .into_iter()
        .map(|(line, id, args, whole)| Use {
            file: PathBuf::from("f.rs"),
            line,
            id,
            args,
            whole,
        })
        .collect();
        assert_eq!(
            check_uses(&uses, &resources, &["t.ftl"]),
            [
                "f.rs:1: `a` takes {\"tag\"}, the call passes {}",
                "f.rs:1: no en-US message `c`",
                "t.ftl: `b.other` is never used",
            ]
        );
    }

    #[test]
    fn variables_come_from_selectors_and_referenced_messages() {
        let mut problems = Vec::new();
        let resources = [Resource {
            locale: "en-US",
            path: "t.ftl",
            source: "a = { $n ->\n    [one] One { $what }\n   *[other] Many\n}\nb = { a } and { $more }\n    .hover = { $tip }\n",
        }];
        let m = parse(&resources, &mut problems);
        assert!(problems.is_empty(), "{problems:?}");
        let names = |id: &str| m.needed(id).into_iter().collect::<Vec<_>>();
        assert_eq!(names("a"), ["n", "what"]);
        assert_eq!(names("b"), ["more", "n", "what"]);
        assert_eq!(names("b.hover"), ["tip"]);
    }
}
