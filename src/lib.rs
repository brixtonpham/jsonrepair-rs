#![deny(unsafe_code)]

pub mod core;

#[cfg(feature = "napi-bindings")]
#[allow(unsafe_code)]
mod napi_api;
