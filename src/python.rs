//! Python bindings for Guardian Agent using PyO3
//!
//! The binding accepts Python dicts for action/verdict/metadata payloads.
//! PyO3 does not implement `FromPyObject` for `serde_json::Value`, so dicts
//! are converted recursively by `dict_to_json`. Constructors that mix
//! optional and required parameters carry explicit `#[pyo3(signature)]`
//! annotations (required since ambiguous Option-then-required signatures
//! became a compile error).

use pyo3::prelude::*;
use pyo3::types::{PyAny, PyDict, PyList};
use std::collections::HashMap;
use std::path::PathBuf;

use crate::{
    PolicyValidator, ImmutableLogger, CapabilityGate, GuardianConfig,
    GuardianResult, GuardianError,
};

/// Recursively convert a Python value into a `serde_json::Value`.
/// Keys of nested dicts must be strings (non-string keys are skipped).
fn any_to_json(value: &PyAny) -> serde_json::Value {
    use serde_json::Value;
    if value.is_none() {
        return Value::Null;
    }
    if let Ok(b) = value.extract::<bool>() {
        return Value::Bool(b);
    }
    if let Ok(i) = value.extract::<i64>() {
        return Value::from(i);
    }
    if let Ok(u) = value.extract::<u64>() {
        return Value::from(u);
    }
    if let Ok(f) = value.extract::<f64>() {
        return Value::from(f);
    }
    if let Ok(s) = value.extract::<String>() {
        return Value::String(s);
    }
    if let Ok(dict) = value.downcast::<PyDict>() {
        return dict_to_json(dict);
    }
    if let Ok(list) = value.downcast::<PyList>() {
        return Value::Array(
            list.iter().map(any_to_json).collect(),
        );
    }
    // Dates, objects and anything exotic degrade to their string form
    // rather than silently becoming empty structures.
    Value::String(
        value
            .repr()
            .map(|r| r.to_string())
            .unwrap_or_else(|_| "<unrepr-able object>".to_string()),
    )
}

/// Convert a Python dict into a JSON object (non-string keys are skipped).
fn dict_to_json(dict: &PyDict) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    for (key, value) in dict.iter() {
        if let Ok(k) = key.extract::<String>() {
            map.insert(k, any_to_json(value));
        }
    }
    serde_json::Value::Object(map)
}

/// Convert a JSON value back into a Python object.
fn json_to_py(py: Python, value: &serde_json::Value) -> PyObject {
    use serde_json::Value;
    match value {
        Value::Null => py.None(),
        Value::Bool(b) => b.to_object(py),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_object(py)
            } else if let Some(u) = n.as_u64() {
                u.to_object(py)
            } else {
                n.as_f64().unwrap_or_default().to_object(py)
            }
        }
        Value::String(s) => s.to_object(py),
        Value::Array(items) => {
            let list = PyList::empty(py);
            for item in items {
                list.append(json_to_py(py, item)).expect("append to fresh list");
            }
            list.into()
        }
        Value::Object(map) => {
            let dict = PyDict::new(py);
            for (k, v) in map {
                dict.set_item(k, json_to_py(py, v)).expect("insert into fresh dict");
            }
            dict.into()
        }
    }
}

/// Python wrapper for PolicyValidator
#[pyclass]
pub struct PyPolicyValidator {
    validator: PolicyValidator,
}

#[pymethods]
impl PyPolicyValidator {
    #[new]
    fn new(
        policy_paths: Vec<String>,
        policies: Vec<String>,
        opa_url: Option<String>,
    ) -> PyResult<Self> {
        let paths: Vec<PathBuf> = policy_paths.into_iter().map(PathBuf::from).collect();
        let validator = PolicyValidator::new(paths, policies, opa_url);
        Ok(Self { validator })
    }

    #[pyo3(signature = (action, input_data=None))]
    fn validate(
        &self,
        py: Python,
        action: &PyDict,
        input_data: Option<&PyDict>,
    ) -> PyResult<PyObject> {
        let action_map: HashMap<String, serde_json::Value> =
            serde_json::from_value(dict_to_json(action)).unwrap_or_default();
        let input_map: HashMap<String, serde_json::Value> = match input_data {
            Some(input) => serde_json::from_value(dict_to_json(input)).unwrap_or_default(),
            None => HashMap::new(),
        };

        let rt = tokio::runtime::Runtime::new().unwrap();
        let result = rt
            .block_on(self.validator.validate(&action_map, &input_map))
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(
                format!("Validation error: {}", e)
            ))?;
        Ok(json_to_py(
            py,
            &serde_json::json!({
                "allowed": result.allowed,
                "reason": result.reason,
                "rule": result.rule,
                "needs_reasoning": result.needs_reasoning,
            }),
        ))
    }

    fn reload(&mut self) -> PyResult<()> {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(self.validator.reload())
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(
                format!("Reload error: {}", e)
            ))
    }
}

/// Python wrapper for ImmutableLogger
#[pyclass]
pub struct PyImmutableLogger {
    logger: ImmutableLogger,
}

#[pymethods]
impl PyImmutableLogger {
    #[pyo3(signature = (log_path, signing_key_path=None, rotate_size_mb=100))]
    #[new]
    fn new(
        log_path: String,
        signing_key_path: Option<String>,
        rotate_size_mb: u64,
    ) -> PyResult<Self> {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let logger = rt.block_on(async {
            ImmutableLogger::new(
                log_path,
                signing_key_path.map(PathBuf::from),
                rotate_size_mb,
            ).await
        }).map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(
            format!("Logger creation error: {}", e)
        ))?;

        Ok(Self { logger })
    }

    fn log(
        &self,
        event_type: String,
        action: &PyDict,
        verdict: &PyDict,
        metadata: &PyDict,
    ) -> PyResult<()> {
        let action_json = dict_to_json(action);
        let verdict_json = dict_to_json(verdict);
        let metadata_json = dict_to_json(metadata);

        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(self.logger.log(
            &event_type,
            &action_json,
            &verdict_json,
            &metadata_json,
        )).map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(
            format!("Logging error: {}", e)
        ))
    }

    fn get_device_id(&self) -> String {
        self.logger.get_device_id()
    }
}

/// Python wrapper for CapabilityGate
#[pyclass]
pub struct PyCapabilityGate {
    gate: CapabilityGate,
}

#[pymethods]
impl PyCapabilityGate {
    #[pyo3(signature = (secret_key=None, ttl_seconds=300))]
    #[new]
    fn new(secret_key: Option<Vec<u8>>, ttl_seconds: u64) -> Self {
        Self {
            gate: CapabilityGate::new(secret_key, ttl_seconds),
        }
    }

    fn issue_capability(
        &self,
        action: String,
        resource: String,
        metadata: &PyDict,
    ) -> PyResult<String> {
        let metadata_json = dict_to_json(metadata);

        self.gate.issue_capability(&action, &resource, &metadata_json)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(
                format!("Capability issuance error: {}", e)
            ))
    }

    #[pyo3(signature = (token, expected_action=None, expected_resource=None))]
    fn validate_capability(
        &self,
        py: Python,
        token: String,
        expected_action: Option<String>,
        expected_resource: Option<String>,
    ) -> PyResult<PyObject> {
        let result = self.gate.validate_capability(
            &token,
            expected_action.as_deref(),
            expected_resource.as_deref(),
        ).map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(
            format!("Capability validation error: {}", e)
        ))?;

        let payload_json = result.payload.unwrap_or(serde_json::Value::Null);
        Ok(json_to_py(
            py,
            &serde_json::json!({
                "valid": result.valid,
                "reason": result.reason,
                "payload": payload_json,
            }),
        ))
    }
}

/// Python module definition
#[pymodule]
fn guardian(_py: Python, m: &PyModule) -> PyResult<()> {
    m.add_class::<PyPolicyValidator>()?;
    m.add_class::<PyImmutableLogger>()?;
    m.add_class::<PyCapabilityGate>()?;
    Ok(())
}
