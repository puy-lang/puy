//! `Puy.Logging` (`docs/spec/stdlib/Puy.Logging/README.md`, `docs/spec/bytecode.md` 2.28): the
//! threshold of a logger from the settings of the log, the record a call of the log writes (its
//! fields read from the `TValue`s the Pascal part laid out, formatted by `crate::log`), and the
//! fields of the scope of each task (`TLog.WithFields`), which the tasks it starts copy.
//!
//! The fields of a scope are a Pascal object (`TLogScope`, a reference counted class); the
//! isolate keeps one counted reference of the scope of each task that has one, and lets go of it
//! when the task ends (at its boundary, where a destructor it starts can run) or, for what is
//! left, in the finishing stage.

use std::collections::HashMap;

use super::packed::{Elem as _, each};
use super::report::{ExceptionReport, RuntimeWarning, WarningField};
use super::task::{NumberHash, TaskId};
use super::tvalue::Value;
use super::*;
use crate::bytecode::rtti::{
    FT_CURR, FT_SINGLE, RttiExt, TK_ARRAY, TK_CLASS, TK_CLASSREF, TK_DYNARRAY, TK_ENUMERATION,
    TK_FLOAT, TK_INT64, TK_INTEGER, TK_INTERFACE, TK_LSTRING, TK_RECORD, TK_SET, TK_USTRING,
    TK_WCHAR,
};
use crate::log::{LogField, LogFormat, LogLevel, LogRecord, LogValue};

/// The operations of `LogScope` (`I211`).
const SCOPE_GET: i64 = 0;
const SCOPE_SET: i64 = 1;
/// The scope of the record of an extension the routine reads (`ext_log.rs`).
const SCOPE_OF_RECORD: i64 = 2;

/// The operations of `LogEmit` (`I212`), the first element of its `Head`.
const EMIT_TASK: i64 = 0;
const EMIT_WRITE: i64 = 1;
const EMIT_FAILED: i64 = 2;
const EMIT_TIME: i64 = 3;
const EMIT_FORMAT_JSON: i64 = 4;
/// The records of extensions (`ext_log.rs`): they go through the routine from now on; the next
/// one; a number of it; a text of it. An empty `Head`, which takes no memory, is the end of the
/// routine.
const EMIT_EXT_HOOK: i64 = 5;
const EMIT_EXT_NEXT: i64 = 6;
const EMIT_EXT_INT: i64 = 7;
const EMIT_EXT_TEXT: i64 = 8;

/// The forms `LogEmit` writes a record in: that of the settings of the log, text, JSON Lines.
const FORM_SETTINGS: i64 = 0;
const FORM_TEXT: i64 = 1;
const FORM_JSON: i64 = 2;

/// The shape of an entry of `LogWrite` / `LogEmit` whose value is a string of JSON text written
/// already (the typed conversion of a record or an instance; `Puy.Logging`).
const SHAPE_JSON: i64 = -2;

/// How deep the values of a record are followed (an array of `TValue` may hold itself): a deeper
/// value is written as the name of its type.
const MAX_DEPTH: u32 = 16;

/// The `UInt64` width code of an ordinal type entry (`docs/spec/bytecode.md` 2.2).
const SHAPE_UINT64: u8 = 7;

/// The days from 1899-12-30 (the day 0 of `TDateTime`) to 1970-01-01.
const DATE_DELTA_UNIX: i64 = 25569;
const MS_PER_DAY: i64 = 86_400_000;

/// The scopes of the tasks of an isolate: the counted `TLogScope` of each task that has one
/// (kept here rather than in the task, so that a task costs nothing more without it).
#[derive(Default)]
pub(super) struct LogScopes {
    tasks: HashMap<TaskId, Slot, NumberHash>,
}

impl Isolate {
    /// The running task's scope.
    pub(super) fn log_scope(&self) -> Option<Slot> {
        self.log_scopes.tasks.get(&self.sched.current).copied()
    }

    /// The task `child`, started by the running task, starts with its scope.
    pub(super) fn log_scope_started(&mut self, child: TaskId) -> Result<(), BadRef> {
        if self.log_scopes.tasks.is_empty() {
            return Ok(());
        }
        if let Some(&s) = self.log_scopes.tasks.get(&self.sched.current) {
            self.heap.add_ref_obj(s)?;
            self.log_scopes.tasks.insert(child, s);
        }
        Ok(())
    }

    /// The running task ends: lets go of its scope.
    pub(super) fn log_scope_finished(&mut self) -> Result<(), BadRef> {
        if self.log_scopes.tasks.is_empty() {
            return Ok(());
        }
        match self.log_scopes.tasks.remove(&self.sched.current) {
            Some(s) => self.heap.release_obj(s),
            None => Ok(()),
        }
    }

    /// Lets go of the scopes left (tasks that did not reach their end, `Halt` in a scope of the
    /// program task) at the start of the finishing stage, before the `<fini>` of the units and
    /// the release of their global variables.
    pub(super) fn release_log_scopes(&mut self) -> Result<(), BadRef> {
        for (_, s) in std::mem::take(&mut self.log_scopes.tasks) {
            self.heap.release_obj(s)?;
        }
        Ok(())
    }

    /// Runs a `Log…` intrinsic (`docs/spec/bytecode.md` 2.28).
    pub(super) fn op_logging(&mut self, id: u8, ra: usize, rb: usize) -> Step {
        use crate::bytecode::op::intr;
        let r = match id {
            intr::LOG_THRESHOLD => self.op_log_threshold(ra, rb),
            intr::LOG_WRITE => self.op_log_write(ra, rb),
            intr::LOG_EMIT => match self.op_log_emit(ra, rb) {
                Ok(true) => return Step::LogsWritten,
                r => r.map(|_| ()),
            },
            _ => self.op_log_scope(ra, rb),
        };
        match r {
            Ok(()) => Step::Continue,
            Err(e) => e.into_step(),
        }
    }

    /// `LogThreshold(Logger)` (`I209`): `rA :=` the ordinal of the lowest level the settings let
    /// through for the logger `rB` (the longest prefix of its name, at a `.`, that has a level of
    /// its own; `docs/design/logging.md` 5.3).
    fn op_log_threshold(&mut self, ra: usize, rb: usize) -> Result<(), RefError> {
        let name = self.heap.get(self.task.regs[rb])?.text();
        let level = self.sched.log.levels.level_for(&name);
        self.task.regs[ra] = level as i64;
        Ok(())
    }

    /// `LogScope(Op, Scope)` (`I211`): for 0, `rA :=` the running task's scope (`nil`: none;
    /// counted), and for 2 that of the record of an extension being read; for 1, the running task's scope becomes `r(B+1)` (counted; `nil`: none) and
    /// `rA := nil`.
    fn op_log_scope(&mut self, ra: usize, rb: usize) -> Result<(), RefError> {
        let (op, scope) = (self.task.regs[rb], self.task.regs[rb + 1]);
        let id = self.sched.current;
        match op {
            SCOPE_GET | SCOPE_OF_RECORD => {
                let s = if op == SCOPE_GET {
                    self.log_scope().unwrap_or(0)
                } else {
                    self.ext_log_scope()?
                };
                self.heap.add_ref_obj(s)?;
                let old = std::mem::replace(&mut self.task.regs[ra], s);
                self.heap.release_obj(old)?;
            }
            SCOPE_SET => {
                self.heap.add_ref_obj(scope)?;
                let old = if scope == 0 {
                    self.log_scopes.tasks.remove(&id)
                } else {
                    self.log_scopes.tasks.insert(id, scope)
                };
                if let Some(old) = old {
                    self.heap.release_obj(old)?;
                }
                let r = std::mem::take(&mut self.task.regs[ra]);
                self.heap.release_obj(r)?;
            }
            _ => {
                return Err(BadRef {
                    message: format!("`LogScope` of operation {op}"),
                }
                .into());
            }
        }
        Ok(())
    }

    /// `LogWrite(Level, Logger, Msg, Keys, Values, Shape)` (`I210`): writes a record of the level
    /// `rB` of the logger `r(B+1)` with the message `r(B+2)`, of the running task and isolate, at
    /// the time of the program's clock. Its fields are entries of the three arrays: the key, the
    /// value (a `TValue`) and the shape (-1: a field of the value; -2: a field whose value is a
    /// string of JSON text written already; `n` >= 0: a group of the next `n` fields, its value
    /// unused). `rA := 0`.
    fn op_log_write(&mut self, ra: usize, rb: usize) -> Result<(), RefError> {
        let regs = &self.task.regs;
        let (level, logger, msg, keys, values, shape) = (
            regs[rb],
            regs[rb + 1],
            regs[rb + 2],
            regs[rb + 3],
            regs[rb + 4],
            regs[rb + 5],
        );
        let Some(level) = LogLevel::from_ordinal(level) else {
            return Err(BadRef {
                message: format!("`LogWrite` of level {level}"),
            }
            .into());
        };
        let logger = self.heap.get(logger)?.text();
        let message = self.heap.get(msg)?.text();
        let (fields, trailer) = self.log_fields(keys, values, shape)?;
        let record = LogRecord {
            time: self.log_time(),
            level,
            logger,
            message,
            task: self.task.cold.serial,
            isolate: self.link.number,
            fields,
            trailer,
        };
        let text = record.render(self.sched.log.format);
        self.write_log(text.as_bytes());
        self.task.regs[ra] = 0;
        Ok(())
    }

    /// The slots of a dynamic array (none for `nil`).
    fn array_slots(&self, r: Slot) -> Result<Vec<Slot>, RefError> {
        if r == 0 {
            return Ok(Vec::new());
        }
        Ok(match self.heap.array_elems(r)? {
            heap::Elems::Slots(s) => s.to_vec(),
            heap::Elems::Packed(p) => each!(p, v => v.iter().map(|x| x.slot()).collect()),
        })
    }

    /// The fields of a record laid out in the three arrays of `LogWrite` / `LogEmit` (the keys,
    /// the values and the shape), and the trailing lines their exceptions add.
    fn log_fields(
        &mut self,
        keys: Slot,
        values: Slot,
        shape: Slot,
    ) -> Result<(Vec<LogField>, String), RefError> {
        let keys: Vec<Slot> = self.array_slots(keys)?;
        let values: Vec<Slot> = self.array_slots(values)?;
        let shape: Vec<Slot> = self.array_slots(shape)?;
        if values.len() != keys.len() * 3 || shape.len() != keys.len() {
            return Err(BadRef {
                message: "`LogWrite` / `LogEmit` of arrays of different lengths".into(),
            }
            .into());
        }
        let mut trailer = String::new();
        let mut at = 0;
        let mut fields = Vec::new();
        while at < keys.len() {
            let f = self.log_entry(&keys, &values, &shape, &mut at, &mut trailer)?;
            fields.push(f);
        }
        Ok((fields, trailer))
    }

    /// `LogEmit(Head, Texts, Keys, Values, Shape, Error)` (`I212`), by the operation `Head[0]`:
    /// `EMIT_TASK` sets `rA :=` the running task's number; `EMIT_TIME` sets `rA :=` the time of
    /// the program's clock in nanoseconds since 1970 (0 without a clock); `EMIT_WRITE` writes the
    /// record of a handler (`Head` = the operation, the form, the level, the time in nanoseconds
    /// since 1970, the task, the isolate; `Texts` = the logger, the message, optionally the JSON
    /// keys and level names; the fields as for `LogWrite`); `EMIT_FAILED` writes W0035 for the
    /// handler of the class named `Texts[0]` that raised `Error` on a record of the task `Head[1]`.
    /// Both writing operations set `rA := 0`. `EMIT_FORMAT_JSON` returns the JSON object without
    /// writing it or adding a newline. The `EMIT_EXT_…` operations read the records of extensions,
    /// with the piece in `Head[1]`. An empty `Head` is the end of their routine: the result is
    /// `true` for it alone.
    fn op_log_emit(&mut self, ra: usize, rb: usize) -> Result<bool, RefError> {
        let regs = &self.task.regs;
        let (head, texts, keys, values, shape, error) = (
            regs[rb],
            regs[rb + 1],
            regs[rb + 2],
            regs[rb + 3],
            regs[rb + 4],
            regs[rb + 5],
        );
        let head = self.array_slots(head)?;
        let texts: Vec<String> = self
            .array_slots(texts)?
            .into_iter()
            .map(|t| self.heap.get(t).map(|v| v.text()))
            .collect::<Result<_, _>>()?;
        let bad = |what: &str| -> RefError {
            BadRef {
                message: format!("`LogEmit` of {what}"),
            }
            .into()
        };
        match head.first().copied() {
            Some(EMIT_TASK) => {
                self.task.regs[ra] = self.task.cold.serial as i64;
                return Ok(false);
            }
            Some(EMIT_TIME) => {
                self.task.regs[ra] = self.clock.now(&mut self.host).unwrap_or(0);
                return Ok(false);
            }
            Some(EMIT_EXT_HOOK) => self.ext_log_hook(),
            Some(EMIT_EXT_NEXT) => {
                self.task.regs[ra] = i64::from(self.ext_log_next()?);
                return Ok(false);
            }
            Some(op @ (EMIT_EXT_INT | EMIT_EXT_TEXT)) => {
                let [_, i] = head[..] else {
                    return Err(bad("a head of the wrong length"));
                };
                if op == EMIT_EXT_INT {
                    self.task.regs[ra] = self.ext_log_int(i)?;
                } else {
                    let text = self.ext_log_text(i)?;
                    self.put_text(ra, &text)?;
                }
                return Ok(false);
            }
            None => return Ok(true),
            Some(EMIT_WRITE | EMIT_FORMAT_JSON) => {
                let [op, form, level, nanos, task, isolate] = head[..] else {
                    return Err(bad("a head of the wrong length"));
                };
                let [logger, message, options @ ..] = &texts[..] else {
                    return Err(bad("texts of the wrong length"));
                };
                let options = if options.is_empty() {
                    None
                } else {
                    Some(
                        options
                            .split_first_chunk::<7>()
                            .filter(|(_, names)| names.len() == 5)
                            .ok_or_else(|| bad("texts of the wrong length"))?,
                    )
                };
                let format = match form {
                    FORM_SETTINGS if op == EMIT_WRITE => self.sched.log.format,
                    FORM_TEXT if op == EMIT_WRITE => LogFormat::Text,
                    FORM_JSON => LogFormat::Json,
                    _ => return Err(bad(&format!("form {form}"))),
                };
                let level =
                    LogLevel::from_ordinal(level).ok_or_else(|| bad(&format!("level {level}")))?;
                let (fields, trailer) = self.log_fields(keys, values, shape)?;
                // Without a clock, as for `LogWrite`: no time
                let time = match self.clock.now(&mut self.host) {
                    Ok(_) => self.log_time_at(nanos),
                    Err(_) => None,
                };
                let record = LogRecord {
                    time,
                    level,
                    logger: logger.clone(),
                    message: message.clone(),
                    task: task as u64,
                    isolate: isolate as u64,
                    fields,
                    trailer,
                };
                let text = if form == FORM_JSON {
                    let mut json = match options {
                        Some((keys, level_names)) => record.to_json_object_with_keys(
                            keys.each_ref().map(String::as_str),
                            // TLogLevel and LogLevel use the same ordinal order.
                            &level_names[level as usize],
                        ),
                        None => record.to_json_object(),
                    };
                    if op == EMIT_FORMAT_JSON {
                        return self.put_text(ra, &json).map(|()| false);
                    }
                    json.push('\n');
                    json
                } else {
                    record.render(format)
                };
                self.write_log(text.as_bytes());
            }
            Some(EMIT_FAILED) => {
                let [_, task] = head[..] else {
                    return Err(bad("a head of the wrong length"));
                };
                let [handler] = &texts[..] else {
                    return Err(bad("texts of the wrong length"));
                };
                if error == 0 {
                    return Err(bad("no exception"));
                }
                let report = self.build_report(error, 0)?;
                self.write_warning(&log_handler_failed(handler.clone(), report, task as u64));
            }
            op => return Err(bad(&format!("operation {op:?}"))),
        }
        self.task.regs[ra] = 0;
        Ok(false)
    }

    /// The field at entry `*at` of the arrays of `LogWrite` (a group with its fields), moving
    /// `*at` past it.
    fn log_entry(
        &mut self,
        keys: &[Slot],
        values: &[Slot],
        shape: &[Slot],
        at: &mut usize,
        trailer: &mut String,
    ) -> Result<LogField, RefError> {
        let i = *at;
        *at += 1;
        let key = self.heap.get(keys[i])?.text();
        let n = shape[i];
        if n == SHAPE_JSON {
            // The typed conversion of a record or an instance (`Puy.Logging`): in text the JSON
            // quoted as a string, in JSON nested as is
            let v = Value::from_slots(&values[i * 3..i * 3 + 3]);
            let json = self.heap.get(v.r)?.text();
            return Ok(LogField::new(
                key,
                LogValue::Shown {
                    text: json.clone(),
                    json,
                },
            ));
        }
        if n < 0 {
            let v = Value::from_slots(&values[i * 3..i * 3 + 3]);
            let value = self.log_value(v, trailer, 0)?;
            return Ok(LogField::new(key, value));
        }
        let mut inner = Vec::new();
        for _ in 0..n {
            if *at >= keys.len() {
                return Err(BadRef {
                    message: "`LogWrite` of a group past the end of the fields".into(),
                }
                .into());
            }
            inner.push(self.log_entry(keys, values, shape, at, trailer)?);
        }
        Ok(LogField::new(key, LogValue::Group(inner)))
    }

    /// The value of a field (`docs/spec/stdlib/Puy.Logging/README.md` 5): an exception adds its
    /// stack trace and the exceptions attached to it to `trailer`.
    fn log_value(
        &mut self,
        v: Value,
        trailer: &mut String,
        depth: u32,
    ) -> Result<LogValue, RefError> {
        let Some(e) = self.rtti_entry(v.ty) else {
            return Ok(LogValue::Null);
        };
        let (kind, ext) = (e.kind, e.ext.clone());
        let full = self.rtti_full_name(v.ty).to_string();
        Ok(match (kind, &ext) {
            (TK_ENUMERATION, _) if self.is_boolean_entry(v.ty) => LogValue::Bool(v.bits != 0),
            (TK_INTEGER | TK_INT64, RttiExt::Ordinal { shape, .. }) if *shape == SHAPE_UINT64 => {
                LogValue::UInt(v.bits as u64)
            }
            (TK_INTEGER | TK_INT64, _) => LogValue::Int(v.bits),
            (TK_WCHAR | TK_ENUMERATION, _) => LogValue::Str(self.ordinal_text(v.ty, v.bits)),
            (TK_FLOAT, RttiExt::Float(FT_SINGLE)) => {
                // The shortest text of the `Single`, read back as a `Double` (0.1, not
                // 0.10000000149011612)
                let x = slot_f32(v.bits);
                LogValue::Float(x.to_string().parse().unwrap_or(f64::from(x)))
            }
            (TK_FLOAT, RttiExt::Float(FT_CURR)) => LogValue::Float(numfmt::curr_to_f64(v.bits)),
            (TK_FLOAT, _) if is_date_time(&full) => match date_time_text(slot_f64(v.bits)) {
                Some(t) => LogValue::Str(t),
                None => LogValue::Float(slot_f64(v.bits)),
            },
            (TK_FLOAT, _) => LogValue::Float(slot_f64(v.bits)),
            (TK_USTRING, _) => LogValue::Str(self.heap.get(v.r)?.text()),
            (TK_LSTRING, _) => {
                LogValue::Str(String::from_utf8_lossy(self.heap.get_u8(v.r)?).into_owned())
            }
            (TK_SET, RttiExt::Set { base, bits }) => {
                let base = i64::from(*base);
                let words: Vec<i64> = if *bits <= 64 {
                    vec![v.bits]
                } else {
                    self.heap.set_slots(v.r)?.to_vec()
                };
                let mut items = Vec::new();
                for (w, word) in words.iter().enumerate() {
                    for b in 0..64 {
                        if (*word as u64) >> b & 1 != 0 {
                            let elem = Value {
                                ty: base,
                                bits: (w * 64 + b) as i64,
                                r: 0,
                            };
                            items.push(self.log_value(elem, trailer, depth + 1)?);
                        }
                    }
                }
                LogValue::Array(items)
            }
            (TK_CLASS, _) => {
                let h = if v.r != 0 { v.r } else { v.bits };
                if h == 0 {
                    LogValue::Null
                } else if self
                    .heap
                    .obj_class(h)
                    .is_ok_and(|c| self.heap.class_inherits(c, exc::EXCEPTION))
                {
                    let report = self.build_report(h, 0)?;
                    self.exception_value(&report, trailer)
                } else {
                    LogValue::Str(self.rtti_short_name(v.ty))
                }
            }
            (TK_CLASSREF | TK_INTERFACE, _) if v.bits == 0 && v.r == 0 => LogValue::Null,
            (TK_CLASSREF, _) => {
                let ty = u32::try_from(v.bits - 1)
                    .map_err(|_| RefError::Fatal(format!("bad class reference {}", v.bits)))?;
                LogValue::Str(class_decl_name(self.heap.type_name(ty)).to_string())
            }
            (TK_RECORD, _) if full == TINSTANT_NAME => {
                let nanos = if v.r == 0 {
                    0
                } else {
                    self.heap.any_slot(v.r, 0)?
                };
                LogValue::Str(crate::log::LogTimestamp::utc(nanos).rfc3339())
            }
            (TK_ARRAY | TK_DYNARRAY, _) if depth < MAX_DEPTH => {
                LogValue::Array(self.log_array(v, trailer, depth)?)
            }
            _ => LogValue::Str(self.rtti_short_name(v.ty)),
        })
    }

    /// The elements of an array a `TValue` holds.
    fn log_array(
        &mut self,
        v: Value,
        trailer: &mut String,
        depth: u32,
    ) -> Result<Vec<LogValue>, RefError> {
        let (len, w, elem) = self.value_array_shape(v.ty, v.r)?;
        let elem_name = self.rtti_full_name(elem).to_string();
        let flat = self.flat_elem_type(elem);
        let kind = if v.r == 0 {
            bytecode::SLOT_PLAIN
        } else {
            let t = self.heap.agg_type(v.r)?;
            self.heap.slot_kind(t, 0)
        };
        let mut items = Vec::with_capacity(len);
        for i in 0..len {
            let item = if flat.is_some() {
                // A record or static array laid out flat: a `TValue` and a `TInstant` are read,
                // any other is written as the name of its type
                if elem_name == TVALUE_NAME {
                    let x = if v.r == 0 {
                        Value::from_slots(&[0; 3])
                    } else {
                        let slots = self.heap.any_slots(v.r)?.1;
                        Value::from_slots(&slots[i * w..i * w + 3])
                    };
                    self.log_value(x, trailer, depth + 1)?
                } else if elem_name == TINSTANT_NAME {
                    let nanos = if v.r == 0 {
                        0
                    } else {
                        self.heap.any_slot(v.r, i * w)?
                    };
                    LogValue::Str(crate::log::LogTimestamp::utc(nanos).rfc3339())
                } else {
                    LogValue::Str(self.rtti_short_name(elem))
                }
            } else {
                let s = if v.r == 0 {
                    0
                } else {
                    self.heap.any_slot(v.r, i * w)?
                };
                let e = self.slot_value(s, kind, elem)?;
                let x = Value {
                    ty: e.ty,
                    bits: e.bits,
                    r: e.r,
                };
                self.log_value(x, trailer, depth + 1)?
            };
            items.push(item);
        }
        Ok(items)
    }

    /// An exception as the value of a field: `Class: message` in text, its stack trace and the
    /// exceptions attached to it in the record's trailing lines, `puy.exception/1` without
    /// `schema` in JSON.
    fn exception_value(&self, report: &ExceptionReport, trailer: &mut String) -> LogValue {
        report.render_body(trailer, "");
        LogValue::Shown {
            text: format!("{}: {}", report.class, report.message),
            json: report.to_json_object(),
        }
    }
}

/// W0035 (`log-handler-failed`, `docs/spec/tasks.md` 10.3): the handler of the class `handler`
/// raised `report` on a record of the task numbered `task`.
fn log_handler_failed(handler: String, report: ExceptionReport, task: u64) -> RuntimeWarning {
    RuntimeWarning {
        code: "W0035",
        name: "log-handler-failed",
        message: format!(
            "log handler `{handler}` failed: {}: {}",
            report.class, report.message
        ),
        fields: vec![
            ("handler", WarningField::Str(Some(handler))),
            ("task", WarningField::Int(task)),
        ],
        stack: Vec::new(),
        omitted: 0,
        exception: Some(Box::new(report)),
        started: Vec::new(),
        started_by: None,
    }
}

/// The fully qualified names of the types the log writes in a form of their own.
const TINSTANT_NAME: &str = "System.TInstant";
const TVALUE_NAME: &str = "System.TValue";

/// Whether the type is `TDateTime`, `TDate` or `TTime` (written as ISO 8601 without an offset).
fn is_date_time(full: &str) -> bool {
    matches!(full, "System.TDateTime" | "System.TDate" | "System.TTime")
}

/// A `TDateTime` as `TDateTime.ToString` writes it (`2026-11-01T12:04:05.123`, the milliseconds
/// only when not 0; `docs/spec/stdlib/System.SysUtils/DateTime.md`); `None` outside the years 1
/// to 9999.
fn date_time_text(x: f64) -> Option<String> {
    // 0001-01-01 is -693593; a value whose integral part is -693594 is in the year 0
    if !(x > -693_594.0 && x < 2_958_466.0) {
        return None;
    }
    let days = x.trunc() as i64;
    let millis = days * MS_PER_DAY + ((x - days as f64).abs() * MS_PER_DAY as f64).round() as i64;
    let days = millis.div_euclid(MS_PER_DAY);
    // Rounding to milliseconds may carry into 10000-01-01
    if days >= 2_958_466 {
        return None;
    }
    let in_day = millis.rem_euclid(MS_PER_DAY);
    let (year, month, day) = crate::log::civil_from_days(days - DATE_DELTA_UNIX);
    let mut s = format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        in_day / 3_600_000,
        in_day / 60_000 % 60,
        in_day / 1000 % 60
    );
    if in_day % 1000 != 0 {
        s.push_str(&format!(".{:03}", in_day % 1000));
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::date_time_text;

    // `TDateTime` values are written as `TDateTime.ToString` writes them: the milliseconds only
    // when not 0, the days before 1899-12-30 counted back with the time of day as is.
    #[test]
    fn date_time_texts() {
        for (idx, (x, text)) in [
            (0.0, Some("1899-12-30T00:00:00")),
            (46_327.5, Some("2026-11-01T12:00:00")),
            (46_327.503_530_127_32, Some("2026-11-01T12:05:05.003")),
            (-1.25, Some("1899-12-29T06:00:00")),
            (-693_593.0, Some("0001-01-01T00:00:00")),
            (2_958_466.0, None),
            (2_958_465.999_999_995, None),
            (f64::NAN, None),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(date_time_text(x).as_deref(), text, "{idx}");
        }
    }
}
