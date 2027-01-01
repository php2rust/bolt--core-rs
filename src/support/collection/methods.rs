//! Port of the methods of `Illuminate\Support\Collection` 12 that a template
//! can call: those that need no PHP function as an argument and that do not
//! change the collection.

use std::cmp::Ordering;

use php2rs_compatibility_tools::value::compare::loose_equals;
use php2rs_compatibility_tools::value::{Key, PhpArray, Thrown, Value, ops};

use super::{COLLECTION, Collection, unwrap, wrap};
use crate::entity::Outcome;
use crate::support::{arr, json};

/// The arguments of a call.
#[derive(Clone, Copy)]
struct Call<'a>(&'a [Value]);

impl Call<'_> {
    fn value(&self, index: usize) -> Value {
        self.0.get(index).map_or(Value::Null, unwrap)
    }

    fn number(&self, index: usize, default: i64) -> i64 {
        self.0.get(index).map_or(default, ops::to_int)
    }

    fn is_on(&self, index: usize) -> bool {
        self.0.get(index).is_some_and(Value::is_truthy)
    }

    /// `getArrayableItems()`: one value is a list with it.
    fn list(&self, index: usize) -> PhpArray {
        match self.value(index) {
            Value::Array(items) => items,
            Value::Null => PhpArray::new(),
            value => PhpArray::list([value]),
        }
    }

    /// The names in an array, or in all arguments.
    fn names(&self) -> Vec<Key> {
        let names = match self.value(0) {
            Value::Array(names) => names.values().cloned().collect(),
            _ => self.0.to_vec(),
        };
        names.iter().filter_map(Key::from_value).collect()
    }
}

fn collection(items: PhpArray) -> Value {
    Collection::value(COLLECTION, items)
}

/// A list of collections.
fn groups(groups: impl IntoIterator<Item = PhpArray>) -> Value {
    collection(PhpArray::list(groups.into_iter().map(Value::from)))
}

fn kept(items: &PhpArray, is_kept: impl Fn(&Key, &Value) -> bool) -> PhpArray {
    let items = items.iter().filter(|(key, value)| is_kept(key, value));
    PhpArray::from_iter(items.map(|(key, value)| (key.clone(), value.clone())))
}

/// `data_get()`: the value at a path such as `image.alt`.
fn data_get(item: &Value, path: &Value) -> Value {
    if path.is_null() {
        return item.clone();
    }
    let mut found = item.clone();
    for part in arr::text(path).split('.') {
        found = match unwrap(&found) {
            Value::Array(items) => items.get_bytes(part.as_bytes()).cloned(),
            Value::Object(object) => object
                .offset_get(&part.into())
                .and_then(Result::ok)
                .or_else(|| object.properties().get_bytes(part.as_bytes()).cloned()),
            _ => None,
        }
        .unwrap_or_default();
    }
    found
}

/// `in_array()`.
fn contains(list: &PhpArray, value: &Value) -> bool {
    list.values().any(|held| loose_equals(held, value))
}

/// The test of `operatorForWhere()`, from the argument `first` on.
fn condition(call: &Call<'_>) -> impl Fn(&Value) -> bool + use<> {
    let (operator, value) = match call.0.len() {
        0 | 1 => ("=".to_owned(), Value::Bool(true)),
        2 => ("=".to_owned(), call.value(1)),
        _ => (arr::text(&call.value(1)), call.value(2)),
    };
    let path = call.value(0);
    move |item| {
        let held = data_get(item, &path);
        let order = || ops::compare(&held, &value);
        match operator.as_str() {
            "!=" | "<>" => !loose_equals(&held, &value),
            "<" => order() == Ordering::Less,
            ">" => order() == Ordering::Greater,
            "<=" => order() != Ordering::Greater,
            ">=" => order() != Ordering::Less,
            "===" => held == value,
            "!==" => held != value,
            _ => loose_equals(&held, &value),
        }
    }
}

/// Sorts by a part of each item, and keeps the keys.
fn sorted(items: &PhpArray, part: impl Fn(&Key, &Value) -> Value, is_descending: bool) -> Value {
    let mut entries: Vec<_> = items
        .iter()
        .map(|(key, value)| (part(key, value), key.clone(), value.clone()))
        .collect();
    entries.sort_by(|(first, ..), (second, ..)| {
        let order = ops::compare(first, second);
        if is_descending {
            order.reverse()
        } else {
            order
        }
    });
    let entries = entries.into_iter().map(|(_, key, value)| (key, value));
    collection(PhpArray::from_iter(entries))
}

fn flatten(items: &PhpArray, depth: Option<i64>, into: &mut Vec<Value>) {
    for item in items.values() {
        match unwrap(item) {
            Value::Array(items) if depth == Some(1) => into.extend(items.values().cloned()),
            Value::Array(items) => flatten(&items, depth.map(|depth| depth - 1), into),
            _ => into.push(item.clone()),
        }
    }
}

/// `implode()`: joins the items, or a part of each one.
fn implode(items: &PhpArray, call: &Call<'_>) -> Value {
    let is_record = |item: &Value| matches!(unwrap(item), Value::Array(_) | Value::Object(_));
    if items.values().next().is_some_and(is_record) {
        let path = call.value(0);
        let parts = items.values().map(|item| data_get(item, &path));
        let parts = PhpArray::list(parts);
        return arr::implode(&arr::text(&call.value(1)), &parts).into();
    }
    arr::implode(&arr::text(&call.value(0)), items).into()
}

/// `join()`: the last item can have another text in front of it.
fn join(items: &PhpArray, call: &Call<'_>) -> Value {
    let last_glue = arr::text(&call.value(1));
    if last_glue.is_empty() {
        return implode(items, call);
    }
    let mut first = items.clone();
    match (first.pop(), first.is_empty()) {
        (None, _) => "".into(),
        (Some(last), true) => last,
        (Some(last), false) => {
            let first = arr::implode(&arr::text(&call.value(0)), &first);
            format!("{first}{last_glue}{}", arr::text(&last)).into()
        }
    }
}

/// The items in groups, by the text of a part of each one.
fn group_by(items: &PhpArray, path: &Value, keeps_keys: bool) -> Value {
    let mut groups: Vec<(Key, PhpArray)> = Vec::new();
    for (key, item) in items {
        let names = match data_get(item, path) {
            Value::Array(names) => names.values().cloned().collect(),
            name => vec![name],
        };
        for name in names.iter().filter_map(Key::from_value) {
            let place = groups.iter().position(|(held, _)| *held == name);
            let place = place.unwrap_or_else(|| {
                groups.push((name, PhpArray::new()));
                groups.len() - 1
            });
            let Some((_, group)) = groups.get_mut(place) else {
                continue;
            };
            if keeps_keys {
                group.insert(key.clone(), item.clone());
            } else {
                // The list has a next number until it has 2^63 items.
                let _ = group.push(item.clone());
            }
        }
    }
    let groups = groups.into_iter().map(|(name, group)| (name, group.into()));
    collection(PhpArray::from_iter(groups))
}

/// `array_unique()` and the same for a part of each item.
fn unique(items: &PhpArray, path: &Value) -> Value {
    let mut seen = PhpArray::new();
    let mut result = PhpArray::new();
    for (key, item) in items {
        let part = data_get(item, path);
        if !contains(&seen, &part) {
            let _ = seen.push(part);
            result.insert(key.clone(), item.clone());
        }
    }
    collection(result)
}

/// The methods that choose items.
fn choose(items: &PhpArray, name: &str, call: &Call<'_>) -> Option<Value> {
    let chosen = match name {
        "filter" => kept(items, |_, item| item.is_truthy()),
        "where" => {
            let is_right = condition(call);
            kept(items, |_, item| is_right(item))
        }
        "wherein" | "wherenotin" => {
            let (path, list) = (call.value(0), call.list(1));
            let is_in = name == "wherein";
            kept(items, |_, item| {
                contains(&list, &data_get(item, &path)) == is_in
            })
        }
        "wherenull" | "wherenotnull" => {
            let (path, is_null) = (call.value(0), name == "wherenull");
            kept(items, |_, item| data_get(item, &path).is_null() == is_null)
        }
        "only" | "except" if call.value(0).is_null() => items.clone(),
        "only" | "except" => {
            let (names, is_only) = (call.names(), name == "only");
            kept(items, |key, _| names.contains(key) == is_only)
        }
        "diff" | "intersect" => {
            let list = call.list(0);
            let texts: Vec<String> = list.values().map(arr::text).collect();
            let is_common = name == "intersect";
            kept(items, |_, item| {
                texts.contains(&arr::text(item)) == is_common
            })
        }
        "diffkeys" | "intersectbykeys" => {
            let (list, is_common) = (call.list(0), name == "intersectbykeys");
            kept(items, |key, _| list.contains_key(key) == is_common)
        }
        "skip" => items.slice(call.number(0, 0), None, true),
        "take" => {
            let limit = call.number(0, 0);
            let start = limit.min(0);
            items.slice(start, Some(limit.abs()), true)
        }
        "forpage" => {
            let size = call.number(1, 0);
            let start = (call.number(0, 1) - 1).saturating_mul(size).max(0);
            items.slice(start, Some(size), true)
        }
        _ => return None,
    };
    Some(collection(chosen))
}

/// The methods that put the items in another form.
fn change(items: &PhpArray, name: &str, call: &Call<'_>) -> Option<Value> {
    let part = |path: Value| move |_: &Key, item: &Value| data_get(item, &path);
    Some(match name {
        "sort" | "sortdesc" => sorted(items, |_, item| item.clone(), name == "sortdesc"),
        "sortkeys" | "sortkeysdesc" => {
            sorted(items, |key, _| key.to_value(), name == "sortkeysdesc")
        }
        "sortby" => sorted(items, part(call.value(0)), call.is_on(2)),
        "sortbydesc" => sorted(items, part(call.value(0)), true),
        "reverse" => {
            let mut left = items.clone();
            let mut reversed = PhpArray::new();
            while let Some((key, _)) = left.last() {
                let key = key.clone();
                reversed.insert(key.clone(), left.remove(&key).unwrap_or_default());
            }
            collection(reversed)
        }
        "flip" => {
            collection(PhpArray::from_iter(items.iter().filter_map(
                |(key, value)| Some((Key::from_value(value)?, key.to_value())),
            )))
        }
        "flatten" => {
            let mut flat = Vec::new();
            let depth = (!call.value(0).is_null()).then(|| call.number(0, 0));
            flatten(items, depth, &mut flat);
            collection(PhpArray::list(flat))
        }
        "collapse" => {
            let lists: Vec<PhpArray> = items.values().map(unwrap).map(|v| arr::cast(&v)).collect();
            collection(PhpArray::merge(&lists.iter().collect::<Vec<_>>()))
        }
        "pluck" => {
            let (path, key) = (call.value(0), call.value(1));
            let values = items.values();
            collection(if key.is_null() {
                PhpArray::list(values.map(|item| data_get(item, &path)))
            } else {
                PhpArray::from_iter(values.filter_map(|item| {
                    let key = Key::from_value(&data_get(item, &key))?;
                    Some((key, data_get(item, &path)))
                }))
            })
        }
        "keyby" => {
            let path = call.value(0);
            let entries = items
                .values()
                .filter_map(|item| Some((Key::from_value(&data_get(item, &path))?, item.clone())));
            collection(PhpArray::from_iter(entries))
        }
        "groupby" => group_by(items, &call.value(0), call.is_on(1)),
        "unique" => unique(items, &call.value(0)),
        "merge" => collection(PhpArray::merge(&[items, &call.list(0)])),
        "union" => {
            let mut all = items.clone();
            all.union(&call.list(0));
            collection(all)
        }
        "concat" => {
            let mut all = items.clone();
            for item in call.list(0).values() {
                let _ = all.push(item.clone());
            }
            collection(all)
        }
        "chunk" => {
            let size = usize::try_from(call.number(0, 0)).unwrap_or_default();
            let entries: Vec<_> = items.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            let chunks = entries.chunks(size.max(1)).filter(|_| size > 0);
            groups(chunks.map(|chunk| PhpArray::from_iter(chunk.iter().cloned())))
        }
        _ => return None,
    })
}

/// `reduce()` of `min()` and `max()`.
fn extreme(items: &PhpArray, path: &Value, wanted: Ordering) -> Value {
    let values = items.values().map(|item| data_get(item, path));
    let values = values.filter(|value| !value.is_null());
    let best = values.reduce(|best, value| {
        if ops::compare(&value, &best) == wanted {
            value
        } else {
            best
        }
    });
    best.unwrap_or_default()
}

fn sum(items: &PhpArray, path: &Value) -> Outcome<(Value, i64)> {
    let values = items.values().map(|item| data_get(item, path));
    values
        .filter(|value| !value.is_null())
        .try_fold((Value::Int(0), 0), |(sum, count), value| {
            Ok((ops::add(&sum, &value)?, count + 1))
        })
}

/// The methods that give one value.
fn single(items: &PhpArray, name: &str, call: &Call<'_>) -> Option<Outcome<Value>> {
    let path = call.value(0);
    Some(Ok(match name {
        "contains" | "doesntcontain" => {
            let is_there = if call.0.len() == 1 {
                contains(items, &path)
            } else {
                items.values().any(condition(call))
            };
            Value::Bool(is_there == (name == "contains"))
        }
        "firstwhere" => {
            let is_right = condition(call);
            let found = items.values().find(|item| is_right(item));
            found.cloned().map_or(Value::Null, wrap)
        }
        "hasany" => {
            let names = call.names();
            Value::Bool(names.iter().any(|name| items.contains_key(name)))
        }
        "search" => {
            let found = items.iter().find(|(_, item)| loose_equals(item, &path));
            found.map_or(Value::Bool(false), |(key, _)| key.to_value())
        }
        "iskeyempty" | "iskeynotempty" => {
            let value = Key::from_value(&path).and_then(|key| items.get(&key));
            let is_empty = value.is_some_and(|value| !value.is_truthy());
            Value::Bool(is_empty == (name == "iskeyempty"))
        }
        "implode" => implode(items, call),
        "join" => join(items, call),
        "tojson" => json::encoded(&Value::Array(items.clone())),
        "min" => extreme(items, &path, Ordering::Less),
        "max" => extreme(items, &path, Ordering::Greater),
        "sum" => return Some(sum(items, &path).map(|(sum, _)| sum)),
        "avg" | "average" => {
            return Some(sum(items, &path).and_then(|(sum, count)| match count {
                0 => Ok(Value::Null),
                count => ops::div(&sum, &Value::Int(count)),
            }));
        }
        _ => return None,
    }))
}

/// Calls the method with this name in small letters, `None` when there is no
/// such method.
pub(super) fn call(
    items: &PhpArray,
    name: &str,
    arguments: &[Value],
) -> Option<Result<Value, Thrown>> {
    let call = Call(arguments);
    choose(items, name, &call)
        .or_else(|| change(items, name, &call))
        .map(Ok)
        .or_else(|| single(items, name, &call))
}

/// The names of these methods.
pub(super) const NAMES: [&str; 48] = [
    "average",
    "avg",
    "chunk",
    "collapse",
    "concat",
    "contains",
    "diff",
    "diffKeys",
    "doesntContain",
    "except",
    "filter",
    "firstWhere",
    "flatten",
    "flip",
    "forPage",
    "groupBy",
    "hasAny",
    "implode",
    "intersect",
    "intersectByKeys",
    "isKeyEmpty",
    "isKeyNotEmpty",
    "join",
    "keyBy",
    "max",
    "merge",
    "min",
    "only",
    "pluck",
    "reverse",
    "search",
    "skip",
    "sort",
    "sortBy",
    "sortByDesc",
    "sortDesc",
    "sortKeys",
    "sortKeysDesc",
    "sum",
    "take",
    "toJson",
    "union",
    "unique",
    "where",
    "whereIn",
    "whereNotIn",
    "whereNotNull",
    "whereNull",
];
