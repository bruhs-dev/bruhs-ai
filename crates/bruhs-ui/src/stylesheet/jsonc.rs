/// Strip comments and trailing commas in VS Code theme and extension JSON.
pub fn strip_jsonc(input: &str) -> String {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut no_comments = Vec::with_capacity(len);
    let mut i = 0;
    while i < len {
        match bytes[i] {
            b'"' => {
                no_comments.push(b'"');
                i += 1;
                while i < len {
                    let b = bytes[i];
                    no_comments.push(b);
                    i += 1;
                    if b == b'\\' && i < len {
                        no_comments.push(bytes[i]);
                        i += 1;
                    } else if b == b'"' {
                        break;
                    }
                }
            }
            b'/' if i + 1 < len && bytes[i + 1] == b'/' => {
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if i + 1 < len && bytes[i + 1] == b'*' => {
                i += 2;
                while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    if bytes[i] == b'\n' {
                        no_comments.push(b'\n');
                    }
                    i += 1;
                }
                i = (i + 2).min(len);
            }
            b => {
                no_comments.push(b);
                i += 1;
            }
        }
    }

    let mut out = Vec::with_capacity(no_comments.len());
    let mut j = 0;
    while j < no_comments.len() {
        match no_comments[j] {
            b'"' => {
                out.push(b'"');
                j += 1;
                while j < no_comments.len() {
                    let b = no_comments[j];
                    out.push(b);
                    j += 1;
                    if b == b'\\' && j < no_comments.len() {
                        out.push(no_comments[j]);
                        j += 1;
                    } else if b == b'"' {
                        break;
                    }
                }
            }
            b',' => {
                let mut k = j + 1;
                while k < no_comments.len() && no_comments[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < no_comments.len() && matches!(no_comments[k], b'}' | b']') {
                    j += 1;
                } else {
                    out.push(b',');
                    j += 1;
                }
            }
            b => {
                out.push(b);
                j += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}
