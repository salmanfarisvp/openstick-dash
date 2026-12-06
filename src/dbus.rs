//! Thin helpers over zbus: method calls, GetAll, and reading values out of `a{sv}` maps.

use serde::de::DeserializeOwned;
use std::collections::HashMap;
use zbus::{
    zvariant::{DynamicType, OwnedValue, Type, Value},
    Connection,
};

pub type Props = HashMap<String, OwnedValue>;

pub async fn call<B, R>(bus: &Connection, dest: &str, path: &str, iface: &str, method: &str, body: &B) -> zbus::Result<R>
where
    B: serde::Serialize + DynamicType,
    R: DeserializeOwned + Type,
{
    let reply = bus.call_method(Some(dest), path, Some(iface), method, body).await?;
    reply.body().deserialize::<R>()
}

/// Call a method and ignore whatever it returns.
pub async fn call0<B>(bus: &Connection, dest: &str, path: &str, iface: &str, method: &str, body: &B) -> zbus::Result<()>
where
    B: serde::Serialize + DynamicType,
{
    bus.call_method(Some(dest), path, Some(iface), method, body).await?;
    Ok(())
}

pub async fn get_all(bus: &Connection, dest: &str, path: &str, iface: &str) -> zbus::Result<Props> {
    call(bus, dest, path, "org.freedesktop.DBus.Properties", "GetAll", &(iface,)).await
}

pub fn u32_(p: &Props, k: &str) -> Option<u32> {
    p.get(k).and_then(|v| u32::try_from(&**v).ok())
}
pub fn i32_(p: &Props, k: &str) -> Option<i32> {
    p.get(k).and_then(|v| i32::try_from(&**v).ok())
}
#[allow(dead_code)]
pub fn bool_(p: &Props, k: &str) -> Option<bool> {
    p.get(k).and_then(|v| bool::try_from(&**v).ok())
}
pub fn f64_(p: &Props, k: &str) -> Option<f64> {
    p.get(k).and_then(|v| f64::try_from(&**v).ok())
}
pub fn str_(p: &Props, k: &str) -> Option<String> {
    p.get(k)
        .and_then(|v| <&str>::try_from(&**v).ok().map(String::from))
        .filter(|s| !s.is_empty() && s != "--")
}

/// Fields of a D-Bus struct value, e.g. `(ub)`.
pub fn fields<'a>(p: &'a Props, k: &str) -> Vec<&'a Value<'static>> {
    match p.get(k).map(|v| &**v) {
        Some(Value::Structure(s)) => s.fields().iter().collect(),
        _ => vec![],
    }
}

/// An array of object paths (`ao`) or strings (`as`).
pub fn strings(p: &Props, k: &str) -> Vec<String> {
    match p.get(k).map(|v| &**v) {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|v| match v {
                Value::ObjectPath(o) => Some(o.to_string()),
                Value::Str(s) => Some(s.to_string()),
                _ => None,
            })
            .collect(),
        _ => vec![],
    }
}

/// A nested `a{sv}` map.
pub fn dict(p: &Props, k: &str) -> Props {
    p.get(k)
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| HashMap::<String, OwnedValue>::try_from(Value::from(v)).ok())
        .unwrap_or_default()
}
