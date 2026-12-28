//! The arguments of a tool call, which an agent can get wrong in any way.

use memforge_core::{Error, ProcessId, Result, TypeName};
use memforge_pointer::PointerPath;
use serde_json::{Map, Value};

pub struct Arguments(Map<String, Value>);

fn invalid(name: &str, expected: &str) -> Error {
    Error::InvalidInput(format!("`{name}` has to be {expected}"))
}

impl Arguments {
    pub fn new(arguments: Map<String, Value>) -> Self {
        Self(arguments)
    }

    /// Refuses a misspelled argument, which would otherwise have no effect.
    pub fn only(&self, names: &[&str]) -> Result<()> {
        match self.0.keys().find(|key| !names.contains(&key.as_str())) {
            Some(key) => Err(Error::InvalidInput(format!(
                "there is no argument `{}`; the arguments are {}",
                memforge_app::printable(key),
                names.join(", ")
            ))),
            None => Ok(()),
        }
    }

    pub fn text(&self, name: &str) -> Result<Option<String>> {
        match self.0.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            // Agents like to write numbers as such.
            Some(Value::Number(number)) => Ok(Some(number.to_string())),
            Some(_) => Err(invalid(name, "text")),
        }
    }

    pub fn required(&self, name: &str) -> Result<String> {
        self.text(name)?
            .ok_or_else(|| Error::InvalidInput(format!("the argument `{name}` is missing")))
    }

    pub fn number(&self, name: &str, default: u64, max: u64) -> Result<u64> {
        let Some(text) = self.text(name)? else {
            return Ok(default);
        };
        text.parse()
            .ok()
            .filter(|number| *number <= max)
            .ok_or_else(|| invalid(name, &format!("a whole number up to {max}")))
    }

    pub fn flag(&self, name: &str) -> Result<bool> {
        match self.0.get(name) {
            None | Some(Value::Null) => Ok(false),
            Some(Value::Bool(flag)) => Ok(*flag),
            Some(_) => Err(invalid(name, "true or false")),
        }
    }

    pub fn pid(&self) -> Result<ProcessId> {
        let pid = self.required("pid")?.parse();
        pid.map(ProcessId::new)
            .map_err(|_| invalid("pid", "a process id"))
    }

    pub fn address(&self) -> Result<PointerPath> {
        memforge_app::parse_location(&self.required("address")?)
    }

    pub fn data_type(&self) -> Result<TypeName> {
        self.required("type")?.parse()
    }
}
