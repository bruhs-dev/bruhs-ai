use super::*;

const MAX_DEPTH: u8 = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dialect {
    JavaScript,
    Python,
    Shell,
    Plain,
}

pub(super) fn highlight(
    lang: &str,
    cfg: &LangConfig,
    code: &str,
    base: usize,
    out: &mut Vec<Token>,
) {
    let dialect = match lang {
        "javascript" | "typescript" | "jsx" | "tsx" => Dialect::JavaScript,
        "python" => Dialect::Python,
        "bash" => Dialect::Shell,
        _ => Dialect::Plain,
    };
    Scanner {
        cfg,
        dialect,
        depth: 0,
    }
    .expression(code, base, out);
}

#[derive(Clone, Copy)]
struct Scanner<'a> {
    cfg: &'a LangConfig,
    dialect: Dialect,
    depth: u8,
}

impl Scanner<'_> {
    fn expression(self, code: &str, base: usize, out: &mut Vec<Token>) -> usize {
        let Self {
            cfg,
            dialect,
            depth,
        } = self;
        let bytes = code.as_bytes();
        let len = bytes.len();
        let mut i = 0;
        let mut braces = 0usize;
        let mut groups = 0usize;
        let mut operand = true;

        while i < len {
            let b = bytes[i];

            match cfg.comments {
                CommentStyle::CStyle { nested } => {
                    if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
                        let end = scan_to_eol(bytes, i + 2);
                        emit(out, base, i..end, TokenKind::Comment);
                        i = end;
                        continue;
                    }
                    if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
                        let end = scan_c_block_comment(bytes, i, nested);
                        emit(out, base, i..end, TokenKind::Comment);
                        i = end;
                        continue;
                    }
                }
                CommentStyle::Hash { ps_block } => {
                    if ps_block && b == b'<' && i + 1 < len && bytes[i + 1] == b'#' {
                        let end = scan_until_pair(bytes, i + 2, b'#', b'>');
                        emit(out, base, i..end, TokenKind::Comment);
                        i = end;
                        continue;
                    }
                    if b == b'#' {
                        let end = scan_to_eol(bytes, i + 1);
                        emit(out, base, i..end, TokenKind::Comment);
                        i = end;
                        continue;
                    }
                }
                CommentStyle::Lua => {
                    if b == b'-' && i + 1 < len && bytes[i + 1] == b'-' {
                        let end = if i + 3 < len && bytes[i + 2] == b'[' && bytes[i + 3] == b'[' {
                            scan_until_pair(bytes, i + 4, b']', b']')
                        } else {
                            scan_to_eol(bytes, i + 2)
                        };
                        emit(out, base, i..end, TokenKind::Comment);
                        i = end;
                        continue;
                    }
                }
                CommentStyle::Sql => {
                    if b == b'-' && i + 1 < len && bytes[i + 1] == b'-' {
                        let end = scan_to_eol(bytes, i + 2);
                        emit(out, base, i..end, TokenKind::Comment);
                        i = end;
                        continue;
                    }
                    if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
                        let end = scan_c_block_comment(bytes, i, false);
                        emit(out, base, i..end, TokenKind::Comment);
                        i = end;
                        continue;
                    }
                }
                CommentStyle::Haskell => {
                    if b == b'-' && i + 1 < len && bytes[i + 1] == b'-' {
                        let end = scan_to_eol(bytes, i + 2);
                        emit(out, base, i..end, TokenKind::Comment);
                        i = end;
                        continue;
                    }
                    if b == b'{' && i + 1 < len && bytes[i + 1] == b'-' {
                        let end = scan_nested_pair(bytes, i, (b'{', b'-'), (b'-', b'}'));
                        emit(out, base, i..end, TokenKind::Comment);
                        i = end;
                        continue;
                    }
                }
                CommentStyle::Php => {
                    if (b == b'/' && i + 1 < len && bytes[i + 1] == b'/') || b == b'#' {
                        let end = scan_to_eol(bytes, i + 1);
                        emit(out, base, i..end, TokenKind::Comment);
                        i = end;
                        continue;
                    }
                    if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
                        let end = scan_c_block_comment(bytes, i, false);
                        emit(out, base, i..end, TokenKind::Comment);
                        i = end;
                        continue;
                    }
                }
                CommentStyle::None => {}
            }

            if depth > 0 {
                match b {
                    b'{' => braces += 1,
                    b'}' if braces == 0 => return i,
                    b'}' => braces -= 1,
                    b'(' | b'[' => groups += 1,
                    b')' | b']' => groups = groups.saturating_sub(1),
                    b':' if dialect == Dialect::Python
                        && braces == 0
                        && groups == 0
                        && depth < MAX_DEPTH =>
                    {
                        return i + self.literal(&code[i..], base + i, None, out);
                    }
                    _ => {}
                }
            }
            if dialect == Dialect::JavaScript && !b.is_ascii_whitespace() {
                if b == b'/' && operand {
                    let end = regexp(bytes, i + 1);
                    emit(out, base, i..end, TokenKind::String);
                    i = end;
                    operand = false;
                    continue;
                }
                if matches!(b, b'+' | b'-') && bytes.get(i + 1) == Some(&b) {
                    i += 2;
                    continue;
                }
                operand = b"([{,;:=!?&|+-*/%^~>".contains(&b);
            }
            if depth < MAX_DEPTH {
                let prefix = match (dialect, b) {
                    (Dialect::JavaScript, b'`') | (Dialect::Shell, b'"') => Some(0),
                    (Dialect::Python, b'f' | b'F' | b'r' | b'R') => python_prefix(&bytes[i..]),
                    _ => None,
                };
                if let Some(prefix) = prefix {
                    i += self.literal(&code[i..], base + i, Some(prefix), out);
                    continue;
                }
            }

            if cfg.rust_quotes {
                if let Some(end) = try_scan_rust_raw_string(bytes, i) {
                    emit(out, base, i..end, TokenKind::String);
                    i = end;
                    continue;
                }
            }

            if cfg.triple_quotes
                && (b == b'"' || (cfg.single_quote_strings && b == b'\''))
                && i + 2 < len
                && bytes[i + 1] == b
                && bytes[i + 2] == b
            {
                let end = scan_triple_quote(bytes, i + 3, b);
                emit(out, base, i..end, TokenKind::String);
                i = end;
                continue;
            }
            if b == b'"' {
                let end = scan_quoted(bytes, i + 1, b'"', true);
                let is_json_key = matches!(cfg.comments, CommentStyle::None)
                    && skip_spaces(bytes, end).is_some_and(|p| bytes[p] == b':');
                let color = if is_json_key {
                    TokenKind::Name
                } else {
                    TokenKind::String
                };
                emit(out, base, i..end, color);
                i = end;
                continue;
            }
            if cfg.single_quote_strings && b == b'\'' {
                let allow_escape = !cfg.case_insensitive;
                let end = scan_quoted(bytes, i + 1, b'\'', allow_escape);
                emit(out, base, i..end, TokenKind::String);
                i = end;
                continue;
            }
            if cfg.rust_quotes && b == b'\'' {
                if let Some((end, color)) = scan_rust_single_quote(code, i) {
                    emit(out, base, i..end, color);
                    i = end;
                    continue;
                }
            }
            if cfg.backtick_strings && b == b'`' {
                let end = scan_quoted(bytes, i + 1, b'`', true);
                emit(out, base, i..end, TokenKind::String);
                i = end;
                continue;
            }

            if cfg.dollar_vars && b == b'$' {
                let start = i;
                i += 1;
                if i < len && bytes[i] == b'{' {
                    while i < len && bytes[i] != b'}' && bytes[i] != b'\n' {
                        i += 1;
                    }
                    if i < len && bytes[i] == b'}' {
                        i += 1;
                    }
                } else {
                    while i < len && is_ident_continue(bytes[i]) {
                        i += 1;
                    }
                }
                if i > start + 1 {
                    let word = &code[start..i];
                    let color = if matches_word(word, cfg.constants, cfg.case_insensitive) {
                        TokenKind::Constant
                    } else {
                        TokenKind::Name
                    };
                    emit(out, base, start..i, color);
                    continue;
                }
                continue;
            }

            if cfg.at_annotations && b == b'@' && i + 1 < len && is_ident_start(bytes[i + 1]) {
                let start = i;
                i += 2;
                while i < len && is_ident_continue(bytes[i]) {
                    i += 1;
                }
                emit(out, base, start..i, TokenKind::Type);
                continue;
            }

            if b == b'.' && bytes.get(i + 1) == Some(&b'.') {
                i += if bytes[i..].starts_with(b"...") { 3 } else { 2 };
                continue;
            }
            if b.is_ascii_digit() || (b == b'.' && i + 1 < len && bytes[i + 1].is_ascii_digit()) {
                let start = i;
                i = scan_number(bytes, i);
                emit(out, base, start..i, TokenKind::Constant);
                continue;
            }

            if b == b'#'
                && matches!(cfg.comments, CommentStyle::CStyle { .. })
                && i + 1 < len
                && bytes[i + 1].is_ascii_alphabetic()
            {
                let start = i;
                i += 1;
                while i < len && is_ident_continue(bytes[i]) {
                    i += 1;
                }
                emit(out, base, start..i, TokenKind::Keyword);
                continue;
            }

            if is_ident_start(b) {
                let start = i;
                i += 1;
                while i < len && is_ident_continue(bytes[i]) {
                    i += 1;
                }
                let is_cmdlet = if cfg.case_insensitive && cfg.dollar_vars {
                    let mut j = i;
                    while j + 1 < len && bytes[j] == b'-' && is_ident_start(bytes[j + 1]) {
                        j += 2;
                        while j < len && is_ident_continue(bytes[j]) {
                            j += 1;
                        }
                    }
                    if j > i {
                        i = j;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                let word = &code[start..i];
                if dialect == Dialect::JavaScript {
                    operand = matches!(
                        word,
                        "return"
                            | "throw"
                            | "yield"
                            | "case"
                            | "await"
                            | "typeof"
                            | "void"
                            | "delete"
                            | "new"
                            | "instanceof"
                            | "in"
                    );
                }
                let next_non_ws = skip_spaces(bytes, i).map(|p| bytes[p]);
                let color = if is_cmdlet {
                    Some(TokenKind::Name)
                } else if matches_word(word, cfg.keywords, cfg.case_insensitive) {
                    Some(TokenKind::Keyword)
                } else if matches_word(word, cfg.constants, cfg.case_insensitive) {
                    Some(TokenKind::Constant)
                } else if matches_word(word, cfg.types, cfg.case_insensitive) {
                    Some(TokenKind::Type)
                } else if next_non_ws == Some(b'(')
                    || (cfg.rust_quotes && next_non_ws == Some(b'!'))
                {
                    Some(TokenKind::Name)
                } else if !cfg.case_insensitive
                    && b.is_ascii_uppercase()
                    && word.bytes().any(|c| c.is_ascii_lowercase())
                {
                    Some(TokenKind::Type)
                } else if !cfg.case_insensitive
                    && word.len() >= 2
                    && word
                        .bytes()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
                    && word.bytes().any(|c| c.is_ascii_uppercase())
                {
                    Some(TokenKind::Constant)
                } else {
                    None
                };
                if let Some(color) = color {
                    emit(out, base, start..i, color);
                }
                continue;
            }

            i += utf8_char_len(bytes[i]).min(len - i);
        }
        i
    }

    fn literal(
        self,
        code: &str,
        base: usize,
        prefix: Option<usize>,
        out: &mut Vec<Token>,
    ) -> usize {
        let bytes = code.as_bytes();
        let (mut i, delimiter) = if let Some(prefix) = prefix {
            let tail = &bytes[prefix..];
            let width = if self.dialect == Dialect::Python && tail.starts_with(&[tail[0]; 3]) {
                3
            } else {
                1
            };
            (prefix + width, &tail[..width])
        } else {
            (1, b"}".as_slice())
        };
        let mut part = 0;
        while i < bytes.len() {
            let tail = &bytes[i..];
            if tail.starts_with(delimiter) {
                if prefix.is_some() {
                    i += delimiter.len();
                }
                break;
            }
            if bytes[i] == b'\\' {
                i += tail.len().min(2);
                continue;
            }
            match self.dialect {
                Dialect::JavaScript if tail.starts_with(b"${") => {
                    emit(out, base, part..i, TokenKind::String);
                    i += 2;
                }
                Dialect::Python if prefix.is_some() && tail.starts_with(b"{{") => {
                    i += 2;
                    continue;
                }
                Dialect::Python if bytes[i] == b'{' => {
                    emit(out, base, part..i, TokenKind::String);
                    i += 1;
                }
                Dialect::Python if delimiter.len() == 1 && bytes[i] == b'\n' => break,
                Dialect::Shell if bytes[i] == b'$' => {
                    if let Some(len) = shell_variable(tail) {
                        emit(out, base, part..i, TokenKind::String);
                        emit(out, base, i..i + len, TokenKind::Name);
                        i += len;
                        part = i;
                    } else {
                        i += 1;
                    }
                    continue;
                }
                _ => {
                    i += 1;
                    continue;
                }
            }
            let inner = Self {
                depth: self.depth + 1,
                ..self
            };
            i += inner.expression(&code[i..], base + i, out);
            if bytes.get(i) == Some(&b'}') {
                i += 1;
            }
            part = i;
        }
        emit(out, base, part..i, TokenKind::String);
        i
    }
}

fn python_prefix(bytes: &[u8]) -> Option<usize> {
    let width = match (
        bytes[0].to_ascii_lowercase(),
        bytes.get(1)?.to_ascii_lowercase(),
    ) {
        (b'f', b'r') | (b'r', b'f') => 2,
        (b'f', _) => 1,
        _ => return None,
    };
    matches!(bytes.get(width), Some(b'\'' | b'"')).then_some(width)
}

fn shell_variable(bytes: &[u8]) -> Option<usize> {
    let braced = bytes.get(1) == Some(&b'{');
    let mut i = 1 + usize::from(braced);
    match *bytes.get(i)? {
        b'0'..=b'9' | b'?' | b'#' | b'@' | b'*' | b'$' | b'!' | b'-' => i += 1,
        first if is_ident_start(first) => {
            i += 1;
            while bytes.get(i).is_some_and(|&b| is_ident_continue(b)) {
                i += 1;
            }
        }
        _ => return None,
    }
    if braced {
        if bytes.get(i) != Some(&b'}') {
            return None;
        }
        i += 1;
    }
    Some(i)
}

fn regexp(bytes: &[u8], mut i: usize) -> usize {
    let mut class = false;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\n' | b'\r' => break,
            b'\\' => {
                i = (i + 2).min(bytes.len());
                continue;
            }
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => {
                i += 1;
                while bytes.get(i).is_some_and(u8::is_ascii_alphabetic) {
                    i += 1;
                }
                break;
            }
            _ => {}
        }
        i += 1;
    }
    i
}
