//! Python bindings for Guardian Agent using PyO3

use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};
use std::collections::HashMap;
use std::path::PathBuf;

use crate::{
    PolicyValidator, ImmutableLogger, CapabilityGate, GuardianConfig,
    GuardianResult, GuardianError,
};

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

    fn validate(
        &self,
        action: &PyDict,
        input_data: Option<&PyDict>,
        py: Python,
    ) -> PyResult<PyObject> {
        // Convert Python dicts to JSON using PyO3's built-in conversion
        let action_json: serde_json::Value = action
            .extract::<HashMap<String, serde_json::Value>>()
            .map(|map| serde_json::to_value(map).unwrap_or_default())
            .unwrap_or_default();

        let input_json = if let Some(input) = input_data {
            input
                .extract::<HashMap<String, serde_json::Value>>()
                .map(|map| serde_json::to_value(map).unwrap_or_default())
                .unwrap_or_default()
        } else {
            serde_json::json!({})
        };

        // Convert to HashMap
        let action_map: HashMap<String, serde_json::Value> = 
            serde_json::from_value(action_json).unwrap_or_default();
        let input_map: HashMap<String, serde_json::Value> = 
            serde_json::from_value(input_json).unwrap_or_default();

        // Validate (async, but we'll use block_on for now)
        let rt = tokio::runtime::Runtime::new().unwrap();
        match rt.block_on(self.validator.validate(&action_map, &input_map)) {
            Ok(result) => {
                let result_dict = PyDict::new(py);
                result_dict.set_item("allowed", result.allowed)?;
                result_dict.set_item("reason", result.reason)?;
                result_dict.set_item("rule", result.rule)?;
                result_dict.set_item("needs_reasoning", result.needs_reasoning)?;
                Ok(result_dict.into())
            }
            Err(e) => Err(PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(
                format!("Validation error: {}", e)
            )),
        }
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
        py: Python,
    ) -> PyResult<()> {
        // Convert Python dicts to JSON
        let action_json: serde_json::Value = serde_json::to_value(
            action.extract::<HashMap<String, serde_json::Value>>()
                .unwrap_or_default()
        ).unwrap_or_default();
        
        let verdict_json: serde_json::Value = serde_json::to_value(
            verdict.extract::<HashMap<String, serde_json::Value>>()
                .unwrap_or_default()
        ).unwrap_or_default();
        
        let metadata_json: serde_json::Value = serde_json::to_value(
            metadata.extract::<HashMap<String, serde_json::Value>>()
                .unwrap_or_default()
        ).unwrap_or_default();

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
        py: Python,
    ) -> PyResult<String> {
        let metadata_json: serde_json::Value = serde_json::to_value(
            metadata.extract::<HashMap<String, serde_json::Value>>()
                .unwrap_or_default()
        ).unwrap_or_default();

        self.gate.issue_capability(&action, &resource, &metadata_json)
            .map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(
                format!("Capability issuance error: {}", e)
            ))
    }

    fn validate_capability(
        &self,
        token: String,
        expected_action: Option<String>,
        expected_resource: Option<String>,
        py: Python,
    ) -> PyResult<PyObject> {
        let result = self.gate.validate_capability(
            &token,
            expected_action.as_deref(),
            expected_resource.as_deref(),
        ).map_err(|e| PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(
            format!("Capability validation error: {}", e)
        ))?;

        let result_dict = PyDict::new(py);
        result_dict.set_item("valid", result.valid)?;
        result_dict.set_item("reason", result.reason)?;
        if let Some(payload) = result.payload {
            let payload_dict = PyDict::new(py);
            for (k, v) in payload.as_object().unwrap_or(&serde_json::Map::new()) {
                // Convert JSON value to Python object (simplified)
                let py_val = match v {
                    serde_json::Value::String(s) => s.to_object(py),
                    serde_json::Value::Number(n) => n.as_u64()
                        .unwrap_or(0)
                        .to_object(py),
                    serde_json::Value::Bool(b) => b.to_object(py),
                    _ => serde_json::json!(null).to_object(py),
                };
                payload_dict.set_item(k, py_val)?;
            }
            result_dict.set_item("payload", payload_dict)?;
        }
        Ok(result_dict.into())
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

