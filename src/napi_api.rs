use napi::bindgen_prelude::*;
use napi_derive::napi;

use crate::core::repair_json;

#[napi]
pub fn jsonrepair_native(text: String) -> Result<String> {
    repair_json(&text).map_err(|e| Error::from_reason(e.to_string()))
}
