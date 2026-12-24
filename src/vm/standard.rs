//! Built-in services run only after verification. No dynamic library lookup.
mod files;
pub(super) mod host;
mod json;
use super::*;
use crate::standard::Service;
use std::rc::Rc;

fn string(value: &Value) -> &Rc<str> {
    let Value::Str(s) = value else {
        unreachable!("verified string")
    };
    s
}

fn charge(limits: &mut Limits, bytes: usize) -> Result<(), String> {
    limits.string_bytes = limits
        .string_bytes
        .checked_sub(bytes)
        .ok_or("string limit exceeded")?;
    Ok(())
}

fn text(limits: &mut Limits, s: &str) -> Result<Value, String> {
    charge(limits, s.len())?;
    Ok(Value::Str(s.into()))
}

fn work(limits: &mut Limits, n: usize) -> Result<(), String> {
    // A checked I/O error must never let a caller retry expensive work
    // on an unchanged fuel balance.
    limits.fuel = limits.fuel.checked_sub(n as u64).ok_or_else(|| {
        limits.fuel = 0;
        "instruction limit exceeded"
    })?;
    Ok(())
}

pub(super) fn invoke(
    id: Id,
    f: &Function,
    frame: &[Value],
    limits: &mut Limits,
    out: &mut impl Write,
    host_io: bool,
) -> Result<Value, String> {
    use Service::*;
    use Value::{Bool, Float, Int, Str};
    let service = Service::decode(id).expect("verified service");
    let s = || string(&frame[0]);
    let other = || string(&frame[1]).as_ref();
    let x = || float(&frame[0]);
    let value = match service {
        _ if (50..80).contains(&id) => match json::run(service, frame, limits) {
            Ok(value) => value,
            Err(e) if service.signature().throws => {
                return sum::pack(f.result, 1, text(limits, &e)?, limits)
            }
            Err(e) => return Err(e),
        },
        Expect => {
            if !boolean(&frame[0]) {
                return Err(format!("assertion failed: {}", other()));
            }
            Value::Nil
        }
        Write => {
            limits.output_bytes = limits
                .output_bytes
                .checked_sub(s().len())
                .ok_or("output limit exceeded")?;
            out.write_all(s().as_bytes()).map_err(|e| e.to_string())?;
            Value::Nil
        }
        ReadLine | Read | WriteFile | Append | Exists => {
            if !host_io {
                return Err("host input and file access are disabled".into());
            }
            let result = match service {
                ReadLine => {
                    out.flush().map_err(|e| e.to_string())?;
                    files::line(limits)
                }
                _ => {
                    work(limits, s().len())?;
                    match service {
                        Exists => return Ok(Bool(files::exists(s()))),
                        Read => files::read(s(), limits),
                        WriteFile | Append => {
                            let contents = other();
                            work(limits, contents.len())?;
                            limits.output_bytes = limits
                                .output_bytes
                                .checked_sub(contents.len())
                                .ok_or("output limit exceeded")?;
                            files::write(s(), contents, service == Append).map(|_| Value::Nil)
                        }
                        _ => unreachable!(),
                    }
                }
            };
            match result {
                Ok(value) => value,
                Err(message) => return sum::pack(f.result, 1, text(limits, &message)?, limits),
            }
        }
        Sqrt | Pow => {
            let n = if service == Sqrt {
                x().sqrt()
            } else {
                x().powf(float(&frame[1]))
            };
            if !n.is_finite() {
                let message = if service == Sqrt {
                    "Square root requires a nonnegative number"
                } else {
                    "Power has no finite real result"
                };
                return sum::pack(f.result, 1, text(limits, message)?, limits);
            }
            Float(n)
        }
        Floor => Float(x().floor()),
        Ceil => Float(x().ceil()),
        Round => Float(x().round()),
        Abs => Float(x().abs()),
        ByteCount => Int(s().len() as i64),
        Length => {
            work(limits, s().len())?;
            Int(s().chars().count() as i64)
        }
        Contains | StartsWith | EndsWith => {
            work(
                limits,
                if service == Contains {
                    s().len() + other().len()
                } else {
                    s().len().min(other().len())
                },
            )?;
            Bool(match service {
                Contains => s().contains(other()),
                StartsWith => s().starts_with(other()),
                _ => s().ends_with(other()),
            })
        }
        Trim => {
            work(limits, s().len())?;
            let trimmed = s().trim();
            if trimmed.len() == s().len() {
                Str(s().clone())
            } else {
                text(limits, trimmed)?
            }
        }
        Upper | Lower => {
            work(limits, s().len())?;
            if s().is_ascii() {
                let needs_change = if service == Upper {
                    u8::is_ascii_lowercase
                } else {
                    u8::is_ascii_uppercase
                };
                if !s().as_bytes().iter().any(needs_change) {
                    return Ok(Str(s().clone()));
                }
                charge(limits, s().len())?;
                let mut result = s().clone();
                let value = Rc::make_mut(&mut result);
                if service == Upper {
                    value.make_ascii_uppercase()
                } else {
                    value.make_ascii_lowercase()
                }
                return Ok(Str(result));
            }
            let convert = |c: char| {
                if service == Upper {
                    c.to_uppercase().map(char::len_utf8).sum::<usize>()
                } else {
                    c.to_lowercase().map(char::len_utf8).sum::<usize>()
                }
            };
            // Check the full Unicode expansion before allocating the result.
            let size = s().chars().map(convert).sum();
            charge(limits, size)?;
            let result = if service == Upper {
                s().to_uppercase()
            } else {
                s().to_lowercase()
            };
            Str(result.into())
        }
        ParseInt => {
            work(limits, s().len())?;
            match s().trim().parse::<i64>() {
                Ok(n) => Int(n),
                Err(_) => {
                    return sum::pack(
                        f.result,
                        1,
                        text(limits, "Expected a signed 64-bit integer")?,
                        limits,
                    )
                }
            }
        }
        FromInt => text(limits, &integer(&frame[0]).to_string())?,
        _ => unreachable!("verified service"),
    };
    if f.result.sum().is_some() {
        sum::pack(f.result, 0, value, limits)
    } else {
        Ok(value)
    }
}
