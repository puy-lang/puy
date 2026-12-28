//! What `System.FileSystem.Internal` does the operations of `CallCtx::files` with: it registers its
//! routine, and that takes each operation and gives its outcome.
//!
//! Written by hand, without the attributes: they have no type for an instance of a class of
//! Pascal's, which the open files are.

pub mod native {
    use puy_ext::{
        CallCtx, ErrorExtra, Extension, FileRequest, Function, PasError, Value, fingerprint,
    };

    const SOURCE: &str = "unit System.FileSystem.Internal.Native;

interface

type
  TPerform = reference to procedure(Id: Int64);

  // An operation of `FileOp` (`puy-ext`). Op is 0 for one that was given up.
  TRequest = record
    Op: Integer;
    Path: string;
    Dest: string;
    Bytes: TArray<Byte>;
    Number: Int64;
    Second: Int64;
  end;

procedure Serve(const Perform: TPerform); native;
function TakeRequest(Id: Int64): TRequest; native;
function FileOf(Id: Int64): TRefObject; native;
procedure GiveFile(Id: Int64; const F: TRefObject); native;
procedure GiveBytes(Id: Int64; const Bytes: TArray<Byte>); native;
procedure GiveInt(Id: Int64; const Value: Int64); native;
procedure GiveText(Id: Int64; const S: string); native;
procedure GiveInfo(Id: Int64; Kind: Integer; const Size: Int64; ReadOnly: Boolean;
  HasModified: Boolean; const Modified: Int64; HasAccessed: Boolean; const Accessed: Int64;
  HasCreated: Boolean; const Created: Int64); native;
procedure GiveEntries(Id: Int64; const Names: TArray<string>; const Kinds: TArray<Integer>); native;
procedure GiveError(Id: Int64; NotSupported: Boolean; const Message: string; const Code: Int64;
  Kind: Integer); native;

implementation

end.
";

    /// The registration table of the unit.
    pub static EXTENSION: Extension = Extension {
        unit: "System.FileSystem.Internal.Native",
        source: SOURCE,
        fingerprint: fingerprint(SOURCE),
        functions: &[
            Function::sync("Serve", serve),
            Function::sync("TakeRequest", take_request),
            Function::sync("FileOf", file_of),
            Function::sync("GiveFile", give_file),
            Function::sync("GiveBytes", give_bytes),
            Function::sync("GiveInt", give_int),
            Function::sync("GiveText", give_text),
            Function::sync("GiveInfo", give_info),
            Function::sync("GiveEntries", give_entries),
            Function::sync("GiveError", give_error),
        ],
        classes: &[],
        capabilities: &[],
    };

    type Outcome = Result<Value, PasError>;

    fn serve(ctx: &mut CallCtx<'_>) -> Outcome {
        let perform = ctx.func(0)?;
        ctx.files().serve(perform);
        Ok(Value::Nothing)
    }

    fn take_request(ctx: &mut CallCtx<'_>) -> Outcome {
        let (op, r) = match ctx.files().take(ctx.int(0)?) {
            Some(r) => (r.op as i64, r),
            None => (0, FileRequest::new(puy_ext::FileOp::Open)),
        };
        Ok(Value::Record(vec![
            Value::Int(op),
            Value::Str(r.path),
            Value::Str(r.dest),
            Value::Bytes(r.bytes),
            Value::Int(r.number),
            Value::Int(r.second),
        ]))
    }

    fn file_of(ctx: &mut CallCtx<'_>) -> Outcome {
        match ctx.files().file_of(ctx.int(0)?) {
            Some(file) => ctx.foreign().retain(&file).map(Value::Ref),
            None => Ok(Value::Nil),
        }
    }

    /// Gives `outcome` for the operation of argument 0.
    fn give(ctx: &mut CallCtx<'_>, outcome: Outcome) -> Outcome {
        ctx.files().give(ctx.int(0)?, outcome)?;
        Ok(Value::Nothing)
    }

    fn give_file(ctx: &mut CallCtx<'_>) -> Outcome {
        let file = ctx.reference(1)?.map_or(Value::Nil, Value::Ref);
        give(ctx, Ok(file))
    }

    fn give_bytes(ctx: &mut CallCtx<'_>) -> Outcome {
        let bytes = puy_ext::copy::copied_slice(&ctx.bytes(1)?)?;
        give(ctx, Ok(Value::Bytes(bytes)))
    }

    fn give_int(ctx: &mut CallCtx<'_>) -> Outcome {
        let n = ctx.int(1)?;
        give(ctx, Ok(Value::Int(n)))
    }

    fn give_text(ctx: &mut CallCtx<'_>) -> Outcome {
        let text = ctx.string(1)?;
        give(ctx, Ok(Value::Str(text)))
    }

    fn give_info(ctx: &mut CallCtx<'_>) -> Outcome {
        let mut info = vec![
            Value::Int(ctx.int(1)?),
            Value::Int(ctx.int(2)?),
            Value::Int(ctx.int(3)?),
        ];
        for i in [4, 6, 8] {
            info.push(if ctx.boolean(i)? {
                Value::Int(ctx.int(i + 1)?)
            } else {
                Value::Nil
            });
        }
        give(ctx, Ok(Value::Record(info)))
    }

    fn give_entries(ctx: &mut CallCtx<'_>) -> Outcome {
        let (Value::Array(names), Value::Array(kinds)) = (ctx.value(1)?, ctx.value(2)?) else {
            unreachable!("declared as arrays")
        };
        let entries = names.into_iter().zip(kinds).map(|(name, kind)| {
            let name = name.into_string().unwrap_or_default();
            Value::Record(vec![Value::Str(name), kind])
        });
        let entries = Value::Array(entries.collect());
        give(ctx, Ok(entries))
    }

    fn give_error(ctx: &mut CallCtx<'_>) -> Outcome {
        let class = if ctx.boolean(1)? {
            "ENotSupportedException"
        } else {
            "EInOutError"
        };
        let e = PasError::Raise {
            class: class.into(),
            message: ctx.string(2)?,
            extra: ErrorExtra::Host {
                code: ctx.int(3)?,
                kind: ctx.int(4)?,
            },
        };
        give(ctx, Err(e))
    }
}
