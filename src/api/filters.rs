//! Port of `ApiPlatform\Doctrine\Orm\Filter\SearchFilter`, for the ways to
//! compare that the entities of Bolt use.

use php2rs_compatibility_tools::value::numeric::is_numeric;
use php2rs_compatibility_tools::value::{Key, PhpArray, Thrown, Value};
use php2rs_doctrine_orm::mapping::class_metadata::ClassMetadataInfo;

use crate::api::Resource;
use crate::doctrine::Manager;
use crate::support::arr;

/// Why there is no list for the parameters of a request.
#[derive(Debug)]
pub enum Refused {
    /// The address of a thing is no address.
    Address,
    /// PHP has an exception.
    Failed(Thrown),
}

impl From<Thrown> for Refused {
    fn from(error: Thrown) -> Self {
        Self::Failed(error)
    }
}

/// The conditions of a query for entities with the alias `o`.
#[derive(Debug, Default)]
pub struct Conditions {
    /// `INNER JOIN ...`, one after the other.
    pub joins: String,
    /// The conditions that must all be true.
    pub wheres: Vec<String>,
    /// The values, by the names of their parameters.
    pub parameters: Vec<(String, Value)>,
}

impl Conditions {
    /// Adds a value and gives the text for it in a condition.
    pub fn parameter(&mut self, value: impl Into<Value>) -> String {
        let name = format!("p{}", self.parameters.len());
        let text = format!(":{name}");
        self.parameters.push((name, value.into()));
        text
    }

    /// `$path = $value`, or `$path IN ($values)`.
    fn equal(&mut self, path: &str, mut values: Vec<String>) {
        let condition = if values.len() == 1 {
            let parameter = self.parameter(values.remove(0));
            format!("{path} = {parameter}")
        } else {
            let values = PhpArray::list(values.into_iter().map(Value::from));
            format!("{path} IN ({})", self.parameter(values))
        };
        self.wheres.push(condition);
    }

    /// Values that have one of the texts in them.
    fn contain(&mut self, path: &str, values: Vec<String>) {
        let conditions: Vec<String> = values
            .into_iter()
            .map(|value| {
                let parameter = self.parameter(value);
                format!("{path} LIKE CONCAT('%', {parameter}, '%')")
            })
            .collect();
        self.wheres.push(format!("({})", conditions.join(" OR ")));
    }

    /// Adds the conditions for all parameters of an address that name a
    /// property. The others, and those with a wrong value, have no effect.
    pub fn filter(
        &mut self,
        manager: &Manager,
        resource: Resource,
        filters: &PhpArray,
    ) -> Result<(), Refused> {
        let metadata = manager.get_class_metadata(resource.class());
        let metadata = metadata.map_err(Refused::Failed)?;
        let metadata = metadata.read();
        for (name, value) in filters {
            let name = arr::key_text(name);
            let values = texts(value);
            if values.is_empty() {
                continue;
            }
            if metadata.has_field(&name) {
                self.field(&metadata, resource, &name, values)?;
            } else if metadata.has_association(&name) {
                self.association(&metadata, &name, values)?;
            }
        }
        Ok(())
    }

    fn field(
        &mut self,
        metadata: &ClassMetadataInfo,
        resource: Resource,
        name: &str,
        mut values: Vec<String>,
    ) -> Result<(), Refused> {
        if name == "id" {
            values = values
                .into_iter()
                .map(id_of_address)
                .collect::<Result<_, _>>()?;
        }
        let kind = metadata.get_type_of_field(name).unwrap_or_default();
        if kind == "integer" && !values.iter().all(|value| is_integer(value)) {
            return Ok(());
        }
        let path = format!("o.{name}");
        // The filter of the relations has the strategy `partial`.
        if resource == Resource::Relations {
            self.contain(&path, values);
        } else {
            self.equal(&path, values);
        }
        Ok(())
    }

    /// The entities with a link to one of these others. For a relation PHP has
    /// an error here, because it looks for a part of the number.
    fn association(
        &mut self,
        metadata: &ClassMetadataInfo,
        name: &str,
        values: Vec<String>,
    ) -> Result<(), Refused> {
        let id = |value: String| {
            if is_numeric(value.as_bytes()) {
                Ok(value)
            } else {
                id_of_address(value)
            }
        };
        let values: Vec<String> = values.into_iter().map(id).collect::<Result<_, _>>()?;
        let is_id = |value: &String| is_numeric(value.as_bytes()) || is_integer(value);
        if !values.iter().all(is_id) {
            return Ok(());
        }
        if metadata.is_collection_valued_association(name)
            || metadata.is_association_inverse_side(name)
        {
            let alias = format!("a{}", self.parameters.len());
            self.joins = format!("{} INNER JOIN o.{name} {alias}", self.joins);
            self.equal(&format!("{alias}.id"), values);
        } else {
            self.equal(&format!("o.{name}"), values);
        }
        Ok(())
    }
}

/// `normalizeValues()`: the texts of `name=...` or of `name[]=...`.
fn texts(value: &Value) -> Vec<String> {
    match value {
        Value::Array(values) => values
            .iter()
            .filter(|(key, value)| {
                matches!(key, Key::Int(_)) && matches!(value, Value::String(_) | Value::Int(_))
            })
            .map(|(_, value)| arr::text(value))
            .collect(),
        Value::Null => Vec::new(),
        value => vec![arr::text(value)],
    }
}

/// `FILTER_VALIDATE_INT`.
fn is_integer(value: &str) -> bool {
    let value = value.trim_matches([' ', '\t', '\n', '\r', '\x0b']);
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    (digits == "0" || !digits.starts_with('0'))
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && value.parse::<i64>().is_ok()
}

/// The number in an address such as `/api/contents/5`; any other text as it
/// is. As in PHP, the kind of the resource does not count.
fn id_of_address(value: String) -> Result<String, Refused> {
    if value.starts_with(|c: char| c <= ' ') || value.ends_with(|c: char| c <= ' ') {
        return Err(Refused::Address);
    }
    let id = Resource::ALL
        .iter()
        .find_map(|resource| resource.id_of_address(&value));
    Ok(id.map(str::to_owned).unwrap_or(value))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::integer("5", true)]
    #[case::signs("-5", true)]
    #[case::spaces(" 5 ", true)]
    #[case::zero("0", true)]
    #[case::first_zero("05", false)]
    #[case::text("5a", false)]
    #[case::empty("", false)]
    #[case::two_signs("--5", false)]
    #[case::large("9223372036854775808", false)]
    fn knows_an_integer(#[case] value: &str, #[case] expected: bool) {
        assert_eq!(is_integer(value), expected);
    }

    #[rstest]
    #[case::record("/api/contents/5", "5")]
    #[case::format("/api/fields/12.jsonld", "12")]
    #[case::list("/api/contents", "/api/contents")]
    #[case::other("5", "5")]
    fn reads_the_id_of_an_address(#[case] value: &str, #[case] expected: &str) {
        assert_eq!(
            id_of_address(value.to_owned()).ok().as_deref(),
            Some(expected)
        );
    }
}
