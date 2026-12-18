use std::path::{Path, PathBuf};

struct Source {
    chars: Vec<char>,
}

impl Source {
    fn at(&self, index: usize) -> Option<char> {
        self.chars.get(index).copied()
    }

    fn starts_with(&self, index: usize, text: &str) -> bool {
        text.chars()
            .enumerate()
            .all(|(offset, c)| self.at(index + offset) == Some(c))
    }

    fn text(&self, start: usize, end: usize) -> String {
        self.chars[start..end.min(self.chars.len())]
            .iter()
            .collect()
    }

    fn is_ident(&self, index: usize) -> bool {
        self.at(index)
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
    }

    fn skip_quoted(&self, open: usize) -> usize {
        let mut index = open + 1;
        while let Some(c) = self.at(index) {
            match c {
                '\\' => index += 2,
                '"' => return index + 1,
                _ => index += 1,
            }
        }
        index
    }

    fn skip_raw(&self, start: usize) -> Option<usize> {
        if self.at(start) != Some('r') || (start > 0 && self.is_ident(start - 1)) {
            return None;
        }
        let mut hashes = 0;
        while self.at(start + 1 + hashes) == Some('#') {
            hashes += 1;
        }
        if self.at(start + 1 + hashes) != Some('"') {
            return None;
        }
        let close: String = std::iter::once('"')
            .chain(std::iter::repeat_n('#', hashes))
            .collect();
        let mut index = start + 2 + hashes;
        while index < self.chars.len() {
            if self.starts_with(index, &close) {
                return Some(index + close.chars().count());
            }
            index += 1;
        }
        Some(index)
    }

    fn skip_token(&self, index: usize) -> Option<usize> {
        if let Some(end) = self.skip_raw(index) {
            return Some(end);
        }
        match self.at(index)? {
            '"' => Some(self.skip_quoted(index)),
            '\'' if self.at(index + 1) == Some('\\') => {
                let mut end = index + 2;
                while self.at(end).is_some_and(|c| c != '\'') {
                    end += 1;
                }
                Some(end + 1)
            }
            '\'' if self.at(index + 2) == Some('\'') => Some(index + 3),
            '/' if self.at(index + 1) == Some('/') => {
                let mut end = index;
                while self.at(end).is_some_and(|c| c != '\n') {
                    end += 1;
                }
                Some(end)
            }
            '/' if self.at(index + 1) == Some('*') => {
                let mut end = index + 2;
                while end < self.chars.len() && !self.starts_with(end, "*/") {
                    end += 1;
                }
                Some(end + 2)
            }
            _ => None,
        }
    }

    fn call_end(&self, open: usize) -> usize {
        let mut depth = 0usize;
        let mut index = open;
        while let Some(c) = self.at(index) {
            if let Some(end) = self.skip_token(index) {
                index = end;
                continue;
            }
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return index + 1;
                    }
                }
                _ => {}
            }
            index += 1;
        }
        index
    }

    fn literal(&self, open: usize, end: usize) -> Option<String> {
        let inner = self.text(open + 1, end - 1);
        let inner = inner.trim().trim_end_matches(',').trim_end();
        let body = inner.strip_prefix('"')?.strip_suffix('"')?;
        (!body.contains('"')).then(|| body.to_owned())
    }

    fn chained_calls(&self, mut index: usize) -> Vec<(String, usize, usize)> {
        let mut calls = Vec::new();
        loop {
            while self.at(index).is_some_and(char::is_whitespace) {
                index += 1;
            }
            if self.at(index) != Some('.') {
                return calls;
            }
            index += 1;
            while self.at(index).is_some_and(char::is_whitespace) {
                index += 1;
            }
            let name_start = index;
            while self.is_ident(index) {
                index += 1;
            }
            let name = self.text(name_start, index);
            if name.is_empty() || self.at(index) != Some('(') {
                return calls;
            }
            let end = self.call_end(index);
            calls.push((name, index, end));
            index = end;
        }
    }

    fn statement_start(&self, index: usize) -> usize {
        (0..index)
            .rev()
            .find(|&i| matches!(self.chars[i], ';' | '{'))
            .unwrap_or(0)
    }

    fn mismatches(&self) -> Vec<(usize, String, String)> {
        let mut found = Vec::new();
        let mut index = 0;
        while index < self.chars.len() {
            if let Some(end) = self.skip_token(index) {
                index = end;
                continue;
            }
            if !self.starts_with(index, ".aria_label(") {
                index += 1;
                continue;
            }
            let open = index + ".aria_label".len();
            let end = self.call_end(open);
            let grouped = self
                .text(self.statement_start(index), index)
                .contains("Role::Group");
            if let (Some(name), false) = (self.literal(open, end), grouped) {
                for (call, call_open, call_end) in self.chained_calls(end) {
                    let visible = (call == "child")
                        .then(|| self.literal(call_open, call_end))
                        .flatten()
                        .filter(|text| text.chars().any(char::is_alphanumeric));
                    if let Some(visible) = visible {
                        if !name.to_lowercase().contains(&visible.to_lowercase()) {
                            let line =
                                self.chars[..index].iter().filter(|&&c| c == '\n').count() + 1;
                            found.push((line, name.clone(), visible));
                        }
                    }
                }
            }
            index = end;
        }
        found
    }
}

fn rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

fn mismatches_in(text: &str) -> Vec<(usize, String, String)> {
    Source {
        chars: text.chars().collect(),
    }
    .mismatches()
}

#[test]
fn the_scan_finds_a_name_that_leaves_out_the_visible_label() {
    let text = r#"
        let close = web_button("x").aria_label("Go back to the list").child("All projects");
        let fine = web_button("y").aria_label("Open original thread").child("Open original thread");
        let symbol = div().aria_label("Open in browser").child("↗");
        let group = div().role(Role::Group).aria_label("Request").child("Account access needed");
        let nested = div()
            .aria_label("Retry loading settings")
            .on_click(cx.listener(|this, _, _, cx| this.read(")", cx)))
            .child(svg().path("icons/x.svg"))
            .child("Retry");
        let wrong = div().aria_label("Try again").child("Retry");
    "#;
    let found = mismatches_in(text);
    assert_eq!(
        found,
        [
            (2, "Go back to the list".into(), "All projects".into()),
            (11, "Try again".into(), "Retry".into()),
        ]
    );
}

#[test]
fn every_accessible_name_contains_its_visible_label() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&manifest.join("src"), &mut files);
    rust_files(&manifest.join("../bruhs-ui/src"), &mut files);
    files.sort();
    assert!(files.len() > 100, "found only {} source files", files.len());
    let mut problems = Vec::new();
    for file in files {
        if file.ends_with("views/label_in_name.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        for (line, name, visible) in mismatches_in(&text) {
            problems.push(format!(
                "{}:{line}: accessible name {name:?} leaves out the visible label {visible:?}",
                file.display()
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
