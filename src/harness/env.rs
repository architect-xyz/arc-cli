//! The environment of a plan.
//!
//! The tool inherits the environment of `arc`, so a variable that the plan
//! does not name keeps the value of the person's shell. Each name has one
//! state here: a value, or a removal. When the plan points a client of
//! [`CLIENTS`] at the exchange, each credential variable of that client gets
//! a value or a removal, so the tool cannot send a credential from the shell
//! to the exchange.

use super::clients::CLIENTS;

/// What the tool sees for one variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Var {
    Set(String),
    /// The tool does not inherit the variable.
    Clear,
}

/// The variables of a plan, in the order that the plan named them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Env(Vec<(String, Var)>);

impl Env {
    /// Gives `name` the value. A later [`Self::set`] or [`Self::clear`] of the
    /// same name replaces it.
    pub fn set(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();
        for client in CLIENTS
            .iter()
            .filter(|c| c.base_url.contains(&name.as_str()))
        {
            for credential in client.credentials {
                if !self.names(credential) {
                    self.put(credential.to_string(), Var::Clear);
                }
            }
        }
        self.put(name, Var::Set(value.into()));
    }

    /// Removes `name` from the environment of the tool.
    pub fn clear(&mut self, name: impl Into<String>) {
        self.put(name.into(), Var::Clear);
    }

    /// The value of `name`, if the plan sets it.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find_map(|(n, var)| match var {
            Var::Set(value) if n == name => Some(value.as_str()),
            _ => None,
        })
    }

    /// The variables that the plan sets, with their values.
    pub fn values(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().filter_map(|(name, var)| match var {
            Var::Set(value) => Some((name.as_str(), value.as_str())),
            Var::Clear => None,
        })
    }

    /// Gives the tool these variables and takes the cleared ones away.
    pub fn apply(&self, command: &mut tokio::process::Command) {
        for (name, var) in &self.0 {
            match var {
                Var::Set(value) => command.env(name, value),
                Var::Clear => command.env_remove(name),
            };
        }
    }

    fn names(&self, name: &str) -> bool {
        self.0.iter().any(|(n, _)| n == name)
    }

    fn put(&mut self, name: String, var: Var) {
        match self.0.iter_mut().find(|(n, _)| *n == name) {
            Some((_, slot)) => *slot = var,
            None => self.0.push((name, var)),
        }
    }
}

impl<N: Into<String>, V: Into<String>> FromIterator<(N, V)> for Env {
    fn from_iter<I: IntoIterator<Item = (N, V)>>(vars: I) -> Self {
        let mut env = Self::default();
        for (name, value) in vars {
            env.set(name, value);
        }
        env
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_endpoint_of_the_exchange_takes_each_credential_of_its_client_from_the_shell() {
        let mut env = Env::default();
        env.set("ANTHROPIC_AUTH_TOKEN", "k");
        env.set("ANTHROPIC_BASE_URL", "https://x.test");
        assert_eq!(
            env.0,
            [
                ("ANTHROPIC_AUTH_TOKEN".into(), Var::Set("k".into())),
                ("ANTHROPIC_API_KEY".into(), Var::Clear),
                (
                    "ANTHROPIC_BASE_URL".into(),
                    Var::Set("https://x.test".into())
                ),
            ]
        );
        env.set("ANTHROPIC_API_KEY", "");
        assert_eq!(
            env.get("ANTHROPIC_API_KEY"),
            Some(""),
            "a value replaces the removal"
        );
    }

    #[test]
    fn a_later_set_or_clear_replaces_the_earlier_state() {
        let mut env: Env = [("A", "1"), ("B", "2")].into_iter().collect();
        env.set("A", "3");
        env.clear("B");
        assert_eq!(env.values().collect::<Vec<_>>(), [("A", "3")]);
        env.set("B", "4");
        assert_eq!(env.values().collect::<Vec<_>>(), [("A", "3"), ("B", "4")]);
    }
}
