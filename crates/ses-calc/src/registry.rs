use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;
use ses_check::CalcError;

use crate::method::{Inputs, Method, MethodInfo};
use crate::outcome::Outcome;
use crate::version::MethodVersion;

/// Methods that are not compiled into the program: the sheets people build
/// (`ses-program`), found by id when a calculation names one.
pub trait MethodSource: Send + Sync {
    fn get(&self, id: &str) -> Option<Arc<dyn Method>>;
}

/// Every method the running program knows, built once by a composition root
/// (server, desktop) and shared. Suites receive it; they never build it.
#[derive(Clone, Default)]
pub struct Registry {
    methods: Vec<Arc<dyn Method>>,
    sources: Vec<Arc<dyn MethodSource>>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a method. Panics on a duplicate id: two methods may never claim
    /// one name, and this is caught the first time the program starts.
    pub fn with(mut self, method: impl Method + 'static) -> Self {
        self.add(Arc::new(method));
        self
    }

    pub fn add(&mut self, method: Arc<dyn Method>) {
        assert!(
            self.get(method.id()).is_none(),
            "method id '{}' registered twice",
            method.id()
        );
        self.methods.push(method);
    }

    /// Look in `source` too, for an id no method here has. What it holds can
    /// change while the program runs, so [`Registry::iter`] and
    /// [`Registry::infos`] list only the built-in methods.
    pub fn with_source(mut self, source: Arc<dyn MethodSource>) -> Self {
        self.sources.push(source);
        self
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn Method>> {
        let built_in = self.methods.iter().find(|m| m.id() == id).cloned();
        built_in.or_else(|| self.sources.iter().find_map(|s| s.get(id)))
    }

    pub fn find(&self, id: &str) -> Result<Arc<dyn Method>, CalcError> {
        self.get(id).ok_or_else(|| CalcError::Unknown(id.to_string()))
    }

    pub fn iter(&self) -> impl Iterator<Item = &Arc<dyn Method>> {
        self.methods.iter()
    }

    pub fn infos(&self) -> Vec<MethodInfo> {
        self.methods.iter().map(|m| m.info()).collect()
    }

    /// Bring stored inputs up to the method's current version.
    pub fn migrate(
        &self,
        method: &dyn Method,
        stored: MethodVersion,
        input: Value,
    ) -> Result<Value, CalcError> {
        if stored < method.version() {
            method.migrate(stored, input)
        } else {
            Ok(input)
        }
    }

    /// Evaluate `id` with literal inputs and bound ports.
    pub fn evaluate(
        &self,
        id: &str,
        input: &Value,
        bound: &BTreeMap<String, Value>,
    ) -> Result<Outcome, CalcError> {
        let m = self.find(id)?;
        for p in m.ports().iter().filter(|p| p.required) {
            if bound.get(p.name).is_none_or(Value::is_null) {
                return Err(CalcError::Invalid(format!("{} is not linked.", p.label)));
            }
        }
        m.evaluate(Inputs::new(input, bound))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{Port, PortKind};
    use serde_json::json;

    struct Twice;
    impl Method for Twice {
        fn id(&self) -> &'static str {
            "test.twice"
        }
        fn version(&self) -> MethodVersion {
            MethodVersion::new(2, 0, 0)
        }
        fn name(&self) -> &'static str {
            "Twice"
        }
        fn description(&self) -> &'static str {
            "x times 2, plus the bound offset"
        }
        fn ports(&self) -> &'static [Port] {
            const P: &[Port] = &[Port::required("offset", PortKind::Json, "Offset")];
            P
        }
        fn blank(&self) -> Value {
            json!({"x": 1.0})
        }
        fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
            let x = inputs.value["x"].as_f64().unwrap_or(0.0);
            let off: f64 = inputs.port("offset")?;
            Ok(Outcome::new(json!({"y": 2.0 * x + off})))
        }
        fn migrate(&self, from: MethodVersion, mut input: Value) -> Result<Value, CalcError> {
            // 1.x called the input "value".
            if from.major < 2
                && let Some(v) = input.as_object_mut().and_then(|o| o.remove("value"))
            {
                input["x"] = v;
            }
            Ok(input)
        }
    }

    #[test]
    fn evaluates_migrates_and_requires_ports() {
        let r = Registry::new().with(Twice);
        let mut bound = BTreeMap::new();
        assert!(r.evaluate("test.twice", &json!({"x": 2.0}), &bound).is_err());
        bound.insert("offset".to_string(), json!(1.0));
        let out = r.evaluate("test.twice", &json!({"x": 2.0}), &bound).unwrap();
        assert_eq!(out.result["y"], json!(5.0));
        let m = r.find("test.twice").unwrap();
        let up = r
            .migrate(m.as_ref(), MethodVersion::new(1, 0, 0), json!({"value": 3.0}))
            .unwrap();
        assert_eq!(up, json!({"x": 3.0}));
        assert!(r.find("nope").is_err());
    }

    #[test]
    fn a_source_answers_for_what_is_not_built_in() {
        struct Other;
        impl MethodSource for Other {
            fn get(&self, id: &str) -> Option<Arc<dyn Method>> {
                (id == "other").then(|| Arc::new(Twice) as Arc<dyn Method>)
            }
        }
        let r = Registry::new().with(Twice).with_source(Arc::new(Other));
        assert!(r.get("other").is_some() && r.get("nope").is_none());
        assert_eq!(r.infos().len(), 1);
    }

    #[test]
    #[should_panic(expected = "registered twice")]
    fn duplicate_ids_are_refused() {
        let _ = Registry::new().with(Twice).with(Twice);
    }
}
