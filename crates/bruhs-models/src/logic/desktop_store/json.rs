use super::StoreError;
use serde::{
    de::{IgnoredAny, MapAccess, Visitor},
    Deserializer, Serialize,
};
use serde_json::value::RawValue;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

/// Encode `value` as a raw JSON value for an [`ObjectEdit`].
pub fn raw(value: &impl Serialize) -> Result<Box<RawValue>, StoreError> {
    Ok(serde_json::value::to_raw_value(value)?)
}

/// A JSON object of a document: its keys in document order, each value
/// still the document's own text.
///
/// Parsing refuses an object that repeats a key, so a patch can never pick
/// one copy and leave the other.
#[derive(Debug)]
pub struct Object<'a> {
    text: &'a str,
    open: usize,
    close: usize,
    fields: Vec<(String, &'a RawValue)>,
}

impl<'a> Object<'a> {
    /// Parse `text`, a whole document or a slice of one, as an object with
    /// unique keys. Surrounding whitespace is allowed.
    pub fn parse(text: &'a str) -> Result<Self, StoreError> {
        struct Unique;
        impl<'de> Visitor<'de> for Unique {
            type Value = Vec<(String, &'de RawValue)>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object with unique keys")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut seen = BTreeSet::new();
                let mut fields = Vec::new();
                while let Some((key, value)) = map.next_entry::<String, &'de RawValue>()? {
                    if !seen.insert(key.clone()) {
                        return Err(serde::de::Error::custom(format!("duplicate key `{key}`")));
                    }
                    fields.push((key, value));
                }
                Ok(fields)
            }
        }
        let mut input = serde_json::Deserializer::from_str(text);
        let fields = input.deserialize_map(Unique)?;
        input.end()?;
        let open = text
            .find(|c: char| !c.is_ascii_whitespace())
            .ok_or_else(|| StoreError::Invalid("empty object".into()))?;
        let close = text
            .rfind(|c: char| !c.is_ascii_whitespace())
            .ok_or_else(|| StoreError::Invalid("empty object".into()))?;
        Ok(Self {
            text,
            open,
            close,
            fields,
        })
    }

    /// Parse a raw value of a document as an object.
    pub fn of(value: &'a RawValue) -> Result<Self, StoreError> {
        Self::parse(value.get())
    }

    /// The value of `name`, if present.
    pub fn get(&self, name: &str) -> Option<&'a RawValue> {
        self.fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| *value)
    }

    /// Keys and values in document order.
    pub fn fields(&self) -> impl Iterator<Item = (&str, &'a RawValue)> + '_ {
        self.fields
            .iter()
            .map(|(key, value)| (key.as_str(), *value))
    }

    /// The object's text, as given to [`Object::parse`].
    pub fn text(&self) -> &'a str {
        self.text
    }

    /// How many keys it has.
    pub fn len(&self) -> usize {
        self.fields.len()
    }

    /// Whether it has no keys.
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }
}

/// One change to a key of an object.
#[derive(Clone, Debug)]
pub enum FieldEdit {
    /// Replace the value, or add the key at the end.
    Set(Box<RawValue>),
    /// Remove the key if present.
    Remove,
    /// Edit the nested object in place, keeping its other keys. A missing or
    /// `null` value becomes a new object, unless the edit only removes.
    Merge(ObjectEdit),
    /// Edit the nested array of objects in place. A missing or `null` value
    /// becomes a new array.
    List(ListEdit),
}

/// Changes to some keys of one object. Keys it does not name keep their
/// bytes. Naming a key again replaces the earlier change.
#[derive(Clone, Debug, Default)]
pub struct ObjectEdit {
    entries: Vec<(String, FieldEdit)>,
}

impl ObjectEdit {
    /// No changes.
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace or add `name` with `value`.
    pub fn set(&mut self, name: &str, value: Box<RawValue>) -> &mut Self {
        self.put(name, FieldEdit::Set(value));
        self
    }

    /// Replace or add `name` with `value` encoded as JSON.
    pub fn set_value(
        &mut self,
        name: &str,
        value: &impl Serialize,
    ) -> Result<&mut Self, StoreError> {
        Ok(self.set(name, raw(value)?))
    }

    /// Remove `name`.
    pub fn remove(&mut self, name: &str) -> &mut Self {
        self.put(name, FieldEdit::Remove);
        self
    }

    /// The edit of the nested object `name`, created empty on first use.
    pub fn merge(&mut self, name: &str) -> &mut ObjectEdit {
        let index = match self.entries.iter().position(|(key, _)| key == name) {
            Some(index) if matches!(self.entries[index].1, FieldEdit::Merge(_)) => index,
            _ => self.put(name, FieldEdit::Merge(ObjectEdit::new())),
        };
        match &mut self.entries[index].1 {
            FieldEdit::Merge(edit) => edit,
            _ => unreachable!("merge entry was just ensured"),
        }
    }

    /// Edit the nested array of objects `name` with `edit`.
    pub fn list(&mut self, name: &str, edit: ListEdit) -> &mut Self {
        self.put(name, FieldEdit::List(edit));
        self
    }

    /// The change to `name`, if any.
    pub fn get(&self, name: &str) -> Option<&FieldEdit> {
        self.entries
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, edit)| edit)
    }

    /// Every change, in the order the keys were first named.
    pub fn entries(&self) -> &[(String, FieldEdit)] {
        &self.entries
    }

    /// Whether it changes nothing.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(super) fn put(&mut self, name: &str, edit: FieldEdit) -> usize {
        if let Some(index) = self.entries.iter().position(|(key, _)| key == name) {
            self.entries[index].1 = edit;
            index
        } else {
            self.entries.push((name.to_owned(), edit));
            self.entries.len() - 1
        }
    }

    fn builds_content(&self) -> bool {
        self.entries.iter().any(|(_, edit)| match edit {
            FieldEdit::Remove => false,
            FieldEdit::Merge(inner) => inner.builds_content(),
            FieldEdit::Set(_) | FieldEdit::List(_) => true,
        })
    }

    pub(super) fn sets(&self, name: &str) -> bool {
        match self.get(name) {
            Some(FieldEdit::Merge(inner)) => inner.builds_content(),
            Some(FieldEdit::Set(_) | FieldEdit::List(_)) => true,
            Some(FieldEdit::Remove) | None => false,
        }
    }
}

/// Changes to an array of objects, such as a thread's `messages`, by index.
///
/// The result has [`ListEdit::len`] items. An item below both the old and the
/// new length keeps its bytes, merged with [`ListEdit::item`]'s edit or
/// rebuilt from [`ListEdit::replace`]'s. Items past the old length are built
/// from their edit, so each needs one. Items past the new length are removed.
#[derive(Clone, Debug, Default)]
pub struct ListEdit {
    len: usize,
    items: BTreeMap<usize, (bool, ObjectEdit)>,
}

impl ListEdit {
    /// An edit leaving `len` items.
    pub fn new(len: usize) -> Self {
        Self {
            len,
            items: BTreeMap::new(),
        }
    }

    /// How many items the result has.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the result is empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Merge into item `index`, which still holds the same record (a
    /// streamed reply growing, an edited prompt). Its other keys survive.
    pub fn item(&mut self, index: usize) -> &mut ObjectEdit {
        let entry = self
            .items
            .entry(index)
            .or_insert_with(|| (false, ObjectEdit::new()));
        &mut entry.1
    }

    /// Rebuild item `index` from scratch: a different record now sits there
    /// (after a rewind), so none of the old item's keys may survive.
    pub fn replace(&mut self, index: usize) -> &mut ObjectEdit {
        let entry = self
            .items
            .entry(index)
            .or_insert_with(|| (true, ObjectEdit::new()));
        entry.0 = true;
        &mut entry.1
    }

    /// The edit of item `index` and whether it rebuilds the item.
    pub fn edit_of(&self, index: usize) -> Option<(&ObjectEdit, bool)> {
        self.items.get(&index).map(|(fresh, edit)| (edit, *fresh))
    }
}

/// Byte-range edits against one document, applied together by
/// [`Patch::finish`].
///
/// Every [`Object`] and raw value given to it must borrow the document's own
/// text. Edits may nest (an edit inside a kept item) but must not overlap,
/// and each object may be edited once.
#[derive(Debug)]
pub struct Patch<'a> {
    doc: &'a str,
    edits: Vec<(usize, usize, String)>,
    objects: BTreeSet<usize>,
}

impl<'a> Patch<'a> {
    /// No edits yet to `doc`.
    pub fn new(doc: &'a str) -> Self {
        Self {
            doc,
            edits: Vec::new(),
            objects: BTreeSet::new(),
        }
    }

    /// The document being edited.
    pub fn doc(&self) -> &'a str {
        self.doc
    }

    /// Apply `edit` to `object`, an object of this document at any depth.
    pub fn object(&mut self, object: &Object<'a>, edit: &ObjectEdit) -> Result<(), StoreError> {
        let (base, _) = self.span(object.text)?;
        if !self.objects.insert(base + object.open) {
            return Err(StoreError::Overlap);
        }
        let ends = object
            .fields
            .iter()
            .map(|(_, value)| self.span(value.get()).map(|(_, end)| end))
            .collect::<Result<Vec<_>, _>>()?;
        let mut removed = vec![false; object.fields.len()];
        let mut append = Vec::new();
        for (name, change) in &edit.entries {
            let Some(index) = object.fields.iter().position(|(key, _)| key == name) else {
                if !matches!(change, FieldEdit::Remove)
                    && !matches!(change, FieldEdit::Merge(inner) if !inner.builds_content())
                {
                    append.push(format!("{}:{}", key(name)?, build(change)?));
                }
                continue;
            };
            let value = object.fields[index].1;
            match change {
                FieldEdit::Set(new) => self.replace(value, new.get())?,
                FieldEdit::Remove => removed[index] = true,
                FieldEdit::Merge(inner) if value.get() == "null" => {
                    if inner.builds_content() {
                        self.replace(value, &build_object(inner)?)?;
                    }
                }
                FieldEdit::Merge(inner) => self.object(&Object::of(value)?, inner)?,
                FieldEdit::List(list) if value.get() == "null" => {
                    self.replace(value, &build_list(list)?)?;
                }
                FieldEdit::List(list) => self.list(value, list)?,
            }
        }
        self.sequence(
            base + object.open,
            base + object.close,
            &ends,
            &removed,
            &[],
            &append,
        )
    }

    /// Apply `edit` to `array`, an array of objects of this document.
    pub fn list(&mut self, array: &'a RawValue, edit: &ListEdit) -> Result<(), StoreError> {
        if let Some((&index, _)) = edit.items.range(edit.len..).next() {
            return Err(StoreError::Shape(format!("list item {index}")));
        }
        let items: Vec<&'a RawValue> = serde_json::from_str(array.get())?;
        let (open, close, ends) = self.elements(array, &items)?;
        let removed: Vec<bool> = (0..items.len()).map(|index| index >= edit.len).collect();
        for (index, item) in items.iter().enumerate().take(edit.len) {
            match edit.items.get(&index) {
                Some((true, rebuilt)) => self.replace(item, &build_object(rebuilt)?)?,
                Some((false, merged)) if item.get() == "null" => {
                    self.replace(item, &build_object(merged)?)?;
                }
                Some((false, merged)) => self.object(&Object::of(item)?, merged)?,
                None => {}
            }
        }
        let append = (items.len()..edit.len)
            .map(|index| match edit.items.get(&index) {
                Some((_, item)) => build_object(item),
                None => Err(StoreError::Shape(format!("list item {index}"))),
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.sequence(open, close, &ends, &removed, &[], &append)
    }

    /// Remove items of `array` by index and add raw items at its front and
    /// back, keeping every other item's bytes.
    pub fn splice(
        &mut self,
        array: &'a RawValue,
        remove: &[usize],
        prepend: &[&str],
        append: &[&str],
    ) -> Result<(), StoreError> {
        let items: Vec<&'a RawValue> = serde_json::from_str(array.get())?;
        let (open, close, ends) = self.elements(array, &items)?;
        let mut removed = vec![false; items.len()];
        for &index in remove {
            *removed
                .get_mut(index)
                .ok_or_else(|| StoreError::Shape(format!("item {index}")))? = true;
        }
        let owned = |items: &[&str]| items.iter().map(|item| (*item).to_owned()).collect();
        let prepend: Vec<String> = owned(prepend);
        let append: Vec<String> = owned(append);
        self.sequence(open, close, &ends, &removed, &prepend, &append)
    }

    /// Replace `value`, a value of this document, with raw JSON `with`.
    pub fn replace(&mut self, value: &RawValue, with: &str) -> Result<(), StoreError> {
        let (start, end) = self.span(value.get())?;
        self.edits.push((start, end, with.to_owned()));
        Ok(())
    }

    /// Apply every edit and check that the result is JSON.
    pub fn finish(self) -> Result<String, StoreError> {
        let Self { doc, mut edits, .. } = self;
        if edits.is_empty() {
            return Ok(doc.to_owned());
        }
        edits.sort_by_key(|(start, end, _)| (*start, *end));
        let mut result = String::with_capacity(doc.len());
        let mut cursor = 0;
        for (start, end, value) in edits {
            if start < cursor {
                return Err(StoreError::Overlap);
            }
            result.push_str(&doc[cursor..start]);
            result.push_str(&value);
            cursor = end;
        }
        result.push_str(&doc[cursor..]);
        serde_json::from_str::<IgnoredAny>(&result)?;
        Ok(result)
    }

    fn span(&self, text: &str) -> Result<(usize, usize), StoreError> {
        let start = text
            .as_ptr()
            .addr()
            .checked_sub(self.doc.as_ptr().addr())
            .ok_or(StoreError::Foreign)?;
        let end = start + text.len();
        if end > self.doc.len()
            || !self.doc.is_char_boundary(start)
            || !self.doc.is_char_boundary(end)
        {
            return Err(StoreError::Foreign);
        }
        Ok((start, end))
    }

    fn elements(
        &self,
        array: &RawValue,
        items: &[&RawValue],
    ) -> Result<(usize, usize, Vec<usize>), StoreError> {
        let (open, end) = self.span(array.get())?;
        let ends = items
            .iter()
            .map(|item| self.span(item.get()).map(|(_, end)| end))
            .collect::<Result<Vec<_>, _>>()?;
        Ok((open, end - 1, ends))
    }

    fn sequence(
        &mut self,
        open: usize,
        close: usize,
        ends: &[usize],
        removed: &[bool],
        prepend: &[String],
        append: &[String],
    ) -> Result<(), StoreError> {
        let retained = removed.iter().filter(|gone| !**gone).count();
        let leading = removed.iter().take_while(|gone| **gone).count();
        if leading == ends.len() && leading > 0 {
            self.edits.push((open + 1, close, String::new()));
        } else if leading > 0 {
            let after = ends[leading - 1];
            let comma = self.doc[after..close]
                .find(',')
                .ok_or_else(|| StoreError::Invalid("missing separator".into()))?;
            self.edits
                .push((open + 1, after + comma + 1, String::new()));
        }
        for index in leading..ends.len() {
            if removed[index] {
                self.edits
                    .push((ends[index - 1], ends[index], String::new()));
            }
        }
        if !prepend.is_empty() {
            let mut text = prepend.join(",");
            if retained > 0 {
                text.push(',');
            }
            self.edits.push((open + 1, open + 1, text));
        }
        if !append.is_empty() {
            let mut text = String::new();
            if retained + prepend.len() > 0 {
                text.push(',');
            }
            text.push_str(&append.join(","));
            self.edits.push((close, close, text));
        }
        Ok(())
    }
}

fn key(name: &str) -> Result<String, StoreError> {
    Ok(serde_json::to_string(name)?)
}

fn build(edit: &FieldEdit) -> Result<String, StoreError> {
    match edit {
        FieldEdit::Set(value) => Ok(value.get().to_owned()),
        FieldEdit::Merge(inner) => build_object(inner),
        FieldEdit::List(list) => build_list(list),
        FieldEdit::Remove => Err(StoreError::Shape("removed key".into())),
    }
}

pub(super) fn build_object(edit: &ObjectEdit) -> Result<String, StoreError> {
    let mut parts = Vec::with_capacity(edit.entries.len());
    for (name, change) in &edit.entries {
        match change {
            FieldEdit::Remove => {}
            FieldEdit::Merge(inner) if !inner.builds_content() => {}
            change => parts.push(format!("{}:{}", key(name)?, build(change)?)),
        }
    }
    Ok(format!("{{{}}}", parts.join(",")))
}

fn build_list(list: &ListEdit) -> Result<String, StoreError> {
    let items = (0..list.len)
        .map(|index| match list.items.get(&index) {
            Some((_, item)) => build_object(item),
            None => Err(StoreError::Shape(format!("list item {index}"))),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!("[{}]", items.join(",")))
}
