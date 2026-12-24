//! Immutable documents. Copying a Tara slot only increments an Rc.
//! Charge materialized subtrees and bound depth even for constructed values.
use super::*;
use serde_json::Value as Document;

pub(super) fn document(value: &Value) -> &Document {
    let Value::Json(data) = value else {
        unreachable!("verified Json")
    };
    data
}

fn size(data: &Document, depth: usize) -> Result<usize, String> {
    if depth > 64 {
        return Err("JSON nesting exceeds 64 levels".into());
    }
    let mut bytes = 64;
    match data {
        Document::String(s) => bytes += s.len(),
        Document::Array(items) => {
            for item in items {
                bytes += size(item, depth + 1)?;
            }
        }
        Document::Object(fields) => {
            for (key, item) in fields {
                bytes += key.len() + 64 + size(item, depth + 1)?;
            }
        }
        _ => {}
    }
    Ok(bytes)
}

pub(super) fn wrap(data: Document, limits: &mut Limits) -> Result<Value, String> {
    let bytes = size(&data, 0)?;
    work(limits, bytes / 8)?;
    buffer::charge(limits, bytes)?;
    Ok(Value::Json(Rc::new(data)))
}

pub(super) fn run(service: Service, args: &[Value], limits: &mut Limits) -> Result<Value, String> {
    use Service::*;
    let data = || document(&args[0]);
    let key = || string(&args[1]).as_ref();
    let obj = || data().as_object().ok_or("expected a JSON object");
    let array = || data().as_array().ok_or("expected a JSON array");
    let result = match service {
        Parse => {
            let source = string(&args[0]);
            if source.len() > 1024 * 1024 {
                return Err("JSON input exceeds 1 MiB".into());
            }
            work(limits, source.len())?;
            serde_json::from_str(source).map_err(|e| format!("invalid JSON: {e}"))?
        }
        Stringify => {
            let s = data().to_string();
            work(limits, s.len())?;
            return text(limits, &s);
        }
        AsString => return text(limits, data().as_str().ok_or("expected a JSON string")?),
        AsInt => return Ok(Value::Int(data().as_i64().ok_or("expected a JSON int")?)),
        AsFloat => {
            return Ok(Value::Float(
                data().as_f64().ok_or("expected a JSON number")?,
            ))
        }
        AsBool => return Ok(Value::Bool(data().as_bool().ok_or("expected a JSON bool")?)),
        IsNull => return Ok(Value::Bool(data().is_null())),
        At => {
            let i = usize::try_from(integer(&args[1])).map_err(|_| "negative JSON index")?;
            array()?.get(i).ok_or("JSON index out of bounds")?.clone()
        }
        Count => {
            return Ok(Value::Int(match data() {
                Document::Array(a) => a.len(),
                Document::Object(o) => o.len(),
                _ => return Err("expected a JSON array or object".into()),
            } as i64))
        }
        FromString => Document::from(string(&args[0]).as_ref()),
        JsonInt => integer(&args[0]).into(),
        JsonFloat => serde_json::Number::from_f64(float(&args[0]))
            .ok_or("expected a finite number")?
            .into(),
        JsonBool => boolean(&args[0]).into(),
        Null => Document::Null,
        NewArray => Document::Array(Vec::new()),
        Add => {
            let mut values = array()?.clone();
            values.push(document(&args[1]).clone());
            Document::Array(values)
        }
        New => Document::Object(Default::default()),
        Get => obj()?.get(key()).ok_or("missing dictionary key")?.clone(),
        Set | Remove => {
            let mut fields = obj()?.clone();
            if service == Set {
                fields.insert(key().into(), document(&args[2]).clone());
            } else {
                fields.remove(key());
            }
            Document::Object(fields)
        }
        Has => return Ok(Value::Bool(data().get(key()).is_some())),
        Keys => Document::Array(obj()?.keys().cloned().map(Document::String).collect()),
        _ => unreachable!("JSON service"),
    };
    wrap(result, limits)
}
