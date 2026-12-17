use proc_macro2::{Delimiter, TokenStream, TokenTree};
use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead};
use std::ops::Range;
use std::path::{Path, PathBuf};
use syn::{Attribute, ImplItem, Item, TraitItem, Visibility};

#[derive(Default)]
struct Syntax {
    literals: Vec<Range<usize>>,
    unsafe_lines: HashSet<usize>,
    public_docs: HashSet<usize>,
}

fn public(vis: &Visibility) -> bool {
    matches!(vis, Visibility::Public(_))
}

impl Syntax {
    fn tokens(&mut self, tokens: TokenStream, source: &str, mut statement: Option<usize>) {
        let mut iter = tokens.into_iter().peekable();
        while let Some(token) = iter.next() {
            let start = *statement.get_or_insert_with(|| token.span().start().line);
            match token {
                TokenTree::Literal(literal) => {
                    let span = literal.span().byte_range();
                    if !source[span.clone()].starts_with('/') {
                        self.literals.push(span);
                    }
                }
                TokenTree::Group(group) if group.delimiter() == Delimiter::Brace => {
                    self.tokens(group.stream(), source, None);
                    statement = None;
                }
                TokenTree::Group(group) => self.tokens(group.stream(), source, statement),
                TokenTree::Punct(p) if p.as_char() == ';' => statement = None,
                TokenTree::Ident(ident) if ident == "unsafe" => {
                    let needs_reason = match iter.peek() {
                        Some(TokenTree::Group(body)) => {
                            matches!(body.delimiter(), Delimiter::Brace | Delimiter::Parenthesis)
                        }
                        Some(TokenTree::Ident(next)) => next == "impl" || next == "extern",
                        _ => false,
                    };
                    if needs_reason {
                        self.unsafe_lines.extend([start, ident.span().start().line]);
                    }
                }
                _ => {}
            }
        }
    }

    fn docs(&mut self, attrs: &[Attribute]) {
        for attr in attrs {
            if attr.path().is_ident("doc") {
                self.public_docs
                    .insert(attr.pound_token.span.byte_range().start);
            }
        }
    }

    fn macro_docs(&mut self, rules: TokenStream) {
        let mut tokens = rules.into_iter();
        while let Some(token) = tokens.next() {
            if !matches!(token, TokenTree::Punct(p) if p.as_char() == '=')
                || !matches!(tokens.next(), Some(TokenTree::Punct(p)) if p.as_char() == '>')
            {
                continue;
            }
            let Some(TokenTree::Group(body)) = tokens.next() else {
                continue;
            };
            let mut attrs = Vec::new();
            let mut body = body.stream().into_iter().peekable();
            while let Some(token) = body.next() {
                match token {
                    TokenTree::Punct(p) if p.as_char() == '#' => {
                        if let Some(TokenTree::Group(group)) = body.next() {
                            if matches!(group.stream().into_iter().next(), Some(TokenTree::Ident(id)) if id == "doc")
                            {
                                attrs.push(p.span().byte_range().start);
                            }
                        }
                    }
                    TokenTree::Ident(id)
                        if id == "pub" && matches!(body.peek(), Some(TokenTree::Ident(_))) =>
                    {
                        self.public_docs.extend(attrs.drain(..));
                    }
                    _ => attrs.clear(),
                }
            }
        }
    }

    fn items(&mut self, items: &[Item]) {
        let private_types: HashSet<_> = items
            .iter()
            .filter_map(|item| match item {
                Item::Struct(i) if !public(&i.vis) => Some(&i.ident),
                Item::Union(i) if !public(&i.vis) => Some(&i.ident),
                Item::Enum(i) if !public(&i.vis) => Some(&i.ident),
                Item::Type(i) if !public(&i.vis) => Some(&i.ident),
                _ => None,
            })
            .collect();
        for item in items {
            match item {
                Item::Fn(i) if public(&i.vis) => self.docs(&i.attrs),
                Item::Const(i) if public(&i.vis) => self.docs(&i.attrs),
                Item::Static(i) if public(&i.vis) => self.docs(&i.attrs),
                Item::Type(i) if public(&i.vis) => self.docs(&i.attrs),
                Item::Use(i) if public(&i.vis) => self.docs(&i.attrs),
                Item::TraitAlias(i) if public(&i.vis) => self.docs(&i.attrs),
                Item::Macro(i) if i.mac.path.is_ident("macro_rules") => {
                    if i.attrs.iter().any(|a| a.path().is_ident("macro_export")) {
                        self.docs(&i.attrs);
                    }
                    self.macro_docs(i.mac.tokens.clone());
                }
                Item::Mod(i) if public(&i.vis) => {
                    self.docs(&i.attrs);
                    if let Some((_, children)) = &i.content {
                        self.items(children);
                    }
                }
                Item::Struct(i) if public(&i.vis) => {
                    self.docs(&i.attrs);
                    for f in &i.fields {
                        if public(&f.vis) {
                            self.docs(&f.attrs);
                        }
                    }
                }
                Item::Union(i) if public(&i.vis) => {
                    self.docs(&i.attrs);
                    for f in &i.fields.named {
                        if public(&f.vis) {
                            self.docs(&f.attrs);
                        }
                    }
                }
                Item::Enum(i) if public(&i.vis) => {
                    self.docs(&i.attrs);
                    for variant in &i.variants {
                        self.docs(&variant.attrs);
                        for f in &variant.fields {
                            self.docs(&f.attrs);
                        }
                    }
                }
                Item::Trait(i) if public(&i.vis) => {
                    self.docs(&i.attrs);
                    for associated in &i.items {
                        match associated {
                            TraitItem::Fn(m) => self.docs(&m.attrs),
                            TraitItem::Type(t) => self.docs(&t.attrs),
                            TraitItem::Const(c) => self.docs(&c.attrs),
                            _ => {}
                        }
                    }
                }
                Item::Impl(i) => {
                    if let syn::Type::Path(ty) = i.self_ty.as_ref() {
                        if ty.path.segments.len() == 1
                            && private_types.contains(&ty.path.segments[0].ident)
                        {
                            continue;
                        }
                    }
                    for associated in &i.items {
                        match associated {
                            ImplItem::Fn(m) if public(&m.vis) => self.docs(&m.attrs),
                            ImplItem::Type(t) if public(&t.vis) => self.docs(&t.attrs),
                            ImplItem::Const(c) if public(&c.vis) => self.docs(&c.attrs),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn block_len(s: &str) -> usize {
    let bytes = s.as_bytes();
    let (mut pos, mut depth) = (2, 1);
    while depth > 0 {
        match bytes.get(pos..pos + 2) {
            Some(b"/*") => depth += 1,
            Some(b"*/") => depth -= 1,
            Some(_) => {
                pos += 1;
                continue;
            }
            None => return s.len(),
        }
        pos += 2;
    }
    pos
}

fn legal(text: &str) -> bool {
    let body = text[2..].trim_start_matches(['/', '!', '*', ' ', '\t', '\n', '\r']);
    [
        "SPDX-License-Identifier:",
        "SPDX-FileCopyrightText:",
        "Copyright ",
        "All rights reserved.",
        "Licensed under ",
        "Permission is hereby granted, ",
        "This file is licensed under ",
    ]
    .iter()
    .any(|prefix| body.starts_with(prefix))
}

type Modules = HashMap<PathBuf, HashSet<String>>;

fn exported_modules(parent: &Path) -> HashSet<String> {
    let Ok(src) = std::fs::read_to_string(parent) else {
        return HashSet::new();
    };
    let Ok(file) = syn::parse_file(&src) else {
        return HashSet::new();
    };
    file.items
        .into_iter()
        .filter_map(|item| match item {
            Item::Mod(m) if m.content.is_none() && public(&m.vis) => Some(m.ident.to_string()),
            _ => None,
        })
        .collect()
}

fn public_module(path: &Path, modules: &mut Modules) -> bool {
    if path.ends_with("lib.rs") {
        return true;
    }
    let module = if path.ends_with("mod.rs") {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    let Some(name) = module.file_stem().and_then(|stem| stem.to_str()) else {
        return false;
    };
    let Some(dir) = module.parent() else {
        return false;
    };
    [
        dir.join("lib.rs"),
        dir.join("mod.rs"),
        dir.with_extension("rs"),
    ]
    .into_iter()
    .filter(|parent| parent != path && !parent.is_symlink())
    .any(|parent| {
        modules
            .entry(parent)
            .or_insert_with_key(|key| exported_modules(key))
            .contains(name)
    })
}

fn findings<'a>(
    source: &'a str,
    path: &Path,
    modules: &mut Modules,
) -> Result<Vec<(usize, usize, &'a str)>, String> {
    if !source.contains("//") && !source.contains("/*") {
        return Ok(Vec::new());
    }
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let tokens: TokenStream = source
        .parse()
        .map_err(|e: proc_macro2::LexError| e.to_string())?;
    let mut syntax = Syntax::default();
    if source.contains("///")
        || source.contains("//!")
        || source.contains("/**")
        || source.contains("/*!")
    {
        if let Ok(file) = syn::parse2::<syn::File>(tokens.clone()) {
            if file.attrs.iter().any(|attr| attr.path().is_ident("doc"))
                && public_module(path, modules)
            {
                syntax.docs(&file.attrs);
            }
            syntax.items(&file.items);
        }
    }
    syntax.tokens(tokens, source, None);
    let mut literals = syntax.literals.into_iter().peekable();
    let lines: Vec<_> = source.lines().collect();
    let mut comments = Vec::new();
    let mut pos = 0;
    let mut line = 1;
    while let Some(delta) = source[pos..].find('/') {
        let start = pos + delta;
        line += source[pos..start].matches('\n').count();
        while literals.peek().is_some_and(|span| span.end <= start) {
            literals.next();
        }
        let rest = &source[start..];
        if let Some(span) = literals.peek().filter(|span| span.contains(&start)) {
            pos = span.end;
            line += source[start..pos].matches('\n').count();
            continue;
        }
        let len = if rest.starts_with("//") {
            rest.find('\n').unwrap_or(rest.len())
        } else if rest.starts_with("/*") {
            block_len(rest)
        } else {
            pos = start + 1;
            continue;
        };
        pos = start + len;
        let text = &rest[..len];
        let first = line;
        line += text.matches('\n').count();
        if syntax.public_docs.contains(&start) || legal(text) {
            continue;
        }
        comments.push((first, line, text));
    }
    let mut bad = Vec::new();
    let mut iter = comments.into_iter().peekable();
    while let Some((first, last, text)) = iter.next() {
        if let Some(reason) = text
            .strip_prefix("// SAFETY:")
            .filter(|_| lines[first - 1].trim_start() == text)
        {
            let mut group = vec![(first, last, text)];
            let mut next = last + 1;
            while iter.peek().is_some_and(|(start, _, body)| {
                *start == next
                    && body.starts_with("// ")
                    && lines[next - 1].trim_start() == *body
                    && !["// TODO", "// FIXME", "// WHY:", "// SAFETY:"]
                        .iter()
                        .any(|prefix| body.starts_with(prefix))
            }) {
                group.push(iter.next().unwrap());
                next += 1;
            }
            let explained = !reason.trim().is_empty()
                || group
                    .iter()
                    .skip(1)
                    .any(|(_, _, line)| !line[2..].trim().is_empty());
            if explained && syntax.unsafe_lines.contains(&next) {
                continue;
            }
            bad.extend(group);
        } else {
            bad.push((first, last, text));
        }
    }
    Ok(bad)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut modules = Modules::new();
    for request in io::stdin().lock().lines() {
        proc_macro2::extra::invalidate_current_thread_spans();
        let (path, source): (PathBuf, String) = serde_json::from_str(&request?)?;
        println!(
            "{}",
            match findings(&source, &path, &mut modules) {
                Ok(comments) => serde_json::to_string(&comments)?,
                Err(error) => serde_json::to_string(&error)?,
            }
        );
    }
    Ok(())
}
